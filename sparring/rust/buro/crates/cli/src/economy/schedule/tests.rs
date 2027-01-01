use super::*;
mod supply;
use crate::{
    geography::Geography,
    options::{Options, Policy},
    rules::{Book, Quote},
    strategic::Intel,
    tracking::Registry,
};
fn input(cash: i32) -> (Book, Value) {
    let mut b = Book::default();
    b.build_speed = 700;
    b.multi = 800;
    for (code, price) in [
        ("HTNK", 900),
        ("HARV", 1400),
        ("NAWEAP", 2000),
        ("NAREFN", 2000),
        ("NAHAND", 500),
        ("E2", 100),
    ] {
        b.live.insert(
            code.into(),
            Quote {
                price: Some(price),
                ..Quote::default()
            },
        );
    }
    let v = json!({"tick":16,"frame":256,"rally":[8,7],
        "units":[{"id":"a","type":"HTNK","x":8,"y":7},{"id":"b","type":"HTNK","x":9,"y":7}],
        "buildings":[{"id":"y","type":"NACNST","x":1,"y":2},{"id":"w","type":"NAWEAP","x":6,"y":2},
        {"id":"b1","type":"NAHAND","x":5,"y":2},{"id":"r","type":"NAREFN","x":13,"y":7}],
        "actions":[{"id":"t","kind":"produce","category":"vehicle","type":"HTNK"},
        {"id":"m","kind":"produce","category":"vehicle","type":"HARV"},
        {"id":"f","kind":"produce","category":"building","type":"NAWEAP"},
        {"id":"i","kind":"produce","category":"infantry","type":"E2"}],
        "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
        "economy":{"credits":cash,"powerOutput":200,"powerDrain":30}});
    (b, v)
}
fn at(b: &Book, v: &Value, disabled: bool, f: impl FnOnce(&Turn)) {
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, b);
    let map = Geography::default();
    let mut policy = if disabled {
        Options::parse(["--ablate", "production-search"].map(Into::into))
            .unwrap()
            .policy
    } else {
        Policy::default()
    };
    policy.record_economy = true;
    let intel = Intel::read(&w, b, policy);
    f(&Turn {
        w: &w,
        map: &map,
        ids: &ids,
        book: b,
        intel: &intel,
        policy,
    });
}
fn select(
    t: &Turn,
    p: &Production,
    workers: usize,
    offers: &[(u8, &str)],
) -> (Option<Value>, Vec<String>) {
    let mut market = Investment::default();
    market.active = workers;
    market.desired = 5;
    let mut requests = offers
        .iter()
        .map(|&(priority, code)| Request::from_pair((priority, code)))
        .collect::<Vec<_>>();
    let mut out = vec![];
    let x = Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), p).suggest(
        t,
        &market,
        &Activity::default(),
        &crate::relay::Requests::default(),
        &mut requests,
        &mut out,
    );
    let types = out
        .into_iter()
        .map(|(_, i)| {
            let Offered(a) = i else { panic!() };
            text(a, "type").to_owned()
        })
        .collect();
    (x, types)
}

#[test]
fn only_the_verified_field_vacancy_can_bid_against_the_factory_reserve() {
    let book = crate::rules::tests::compile(
        "[InfantryTypes]\n3=DOG\n[DOG]\nCost=200\nSpeed=8\nSight=9\nDetectDisguise=yes\n[BuildingTypes]\n5=NAWEAP\n6=NAHAND\n[NAWEAP]\nFactory=UnitType\n[NAHAND]\nFactory=InfantryType\n",
    );
    let policy = Policy {
        short_game: Some(true),
        ..Policy::default()
    };
    let mut g = Geography::default();
    g.atlas.opposite = Some(Cell(74, 30));
    for (name, cash, held, alarm, expected) in [
        ("vacant", 2600, true, false, true),
        ("treasury", 1599, true, false, false),
        ("available", 2600, false, false, false),
        ("rear alarm", 2600, true, true, false),
        ("released", 2600, true, false, true),
    ] {
        let (_, mut v) = input(cash);
        v["players"] =
            json!([{"own":true,"country":"Russians"},{"own":false,"human":true,"country":"Arabs"}]);
        v["frame"] = json!(9600);
        v["tick"] = json!(600);
        v["exploredTerrain"] = json!([]);
        v["units"] = json!([
            {"id":"post","type":"DOG","category":"infantry","health":100,"x":14,"y":22,"capabilities":["march"]},
            {"id":"wounded","type":"DOG","category":"infantry","health":25,"x":17,"y":22,"capabilities":["march"]}
        ]);
        v["actions"] = json!([{"id":"dog","kind":"produce","category":"infantry","type":"DOG"}]);
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.country = crate::campaign::Country::Russia;
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &g,
            book: &book,
            intel: &intel,
            policy,
        };
        let p = Production::default();
        let m = Investment::default();
        let mut a = Activity::default();
        if held {
            a.occupied.insert(t.ids.id(w.units[0]));
        }
        if alarm {
            a.rear_alarm = Some(w.home);
        }
        let mut requests = vec![Request::from_pair((239, "DOG"))];
        assert!(frugal::column(&t), "{name}");
        assert!(frugal::defers(&t, &m, &requests[0]), "{name}");
        requests.extend(Request::scout(&t, &a, &p, false));
        assert_eq!(requests.len(), 1 + usize::from(expected), "{name}");
        let mut out = vec![];
        Offers::read(&w, EconomyPolicy::read(&policy.knobs), &p).suggest(
            &t,
            &m,
            &a,
            &crate::relay::Requests::default(),
            &mut requests,
            &mut out,
        );
        assert_eq!(out.len(), usize::from(expected), "{name}");
        if expected {
            assert!(
                matches!(out[0],(217, Offered(o)) if o["id"] == "dog"),
                "{name}"
            );
        }
    }
}

#[test]
fn an_unpriced_or_unknown_offer_cannot_disconnect_the_other_queues() {
    let (mut book, mut v) = input(5000);
    book.live.remove("HARV");
    let requests = [(231, "HARV"), (220, "HTNK"), (205, "E2")];
    for (category, workers, expected) in [
        ("vehicle", 2, vec!["HTNK", "E2"]),
        ("vehicle", 0, vec!["E2"]),
        ("unrecognized", 0, vec!["HTNK", "E2"]),
    ] {
        v["actions"][1]["category"] = category.into();
        at(&book, &v, false, |t| {
            let (report, orders) = select(t, &Production::default(), workers, &requests);
            assert!(report.is_some(), "missing schedule: {category} {workers}");
            assert_eq!(orders, expected, "{category} {workers}");
        });
    }
    v["actions"][1]["category"] = "vehicle".into();
    let (full, _) = input(5000);
    at(&full, &v, false, |t| {
        assert_eq!(
            select(t, &Production::default(), 0, &requests).1,
            ["HARV", "E2"]
        );
    });
}

#[test]
fn tactical_shortage_can_draw_on_expansion_savings_but_not_on_future_cash() {
    let (book, v) = input(2400);
    at(&book, &v, false, |t| {
        let m = Investment::default();
        for (gap, cash, reserve, expected) in [
            (false, 2400, 1900, false),
            (true, 2400, 1900, true),
            (true, 100, 0, false),
            (true, 2400, 0, true),
        ] {
            let mut intel = Intel::read(t.w, t.book, t.policy);
            intel.directive.operation.required = if gap { 5 } else { 0 };
            let turn = Turn {
                intel: &intel,
                ..*t
            };
            let get = |priority: u8, code: &str, lane: usize| {
                Offers::read(
                    t.w,
                    EconomyPolicy::read(&t.policy.knobs),
                    &Production::default(),
                )
                .price(
                    &turn,
                    &m,
                    &Activity::default(),
                    &Request::from_pair((priority, code)),
                    lane,
                )
                .unwrap()
            };
            let items = [get(220, "HTNK", 1), get(200, "E2", 2)];
            let plan = production::schedule(
                Ledger {
                    terms: Terms::Forecast,
                    cash: [cash; 8],
                    reserve,
                },
                &items,
            )
            .unwrap();
            assert_eq!(
                plan.actions.iter().any(|k| k.number == 0 && k.start == 0),
                expected,
                "gap={gap} cash={cash} plan={plan:?}"
            );
            assert!(plan.net.iter().all(|i| *i >= 0));
        }
    });
}

#[test]
fn preserve_mobile_replacement_before_buying_an_unsustainable_duplicate_line() {
    let (b, v) = input(8000);
    at(&b, &v, false, |t| {
        let candidates = [(220, "HTNK"), (224, "NAWEAP"), (233, "HTNK"), (200, "E2")];
        let (d, orders) = select(t, &Production::default(), 1, &candidates);
        assert_eq!(orders, ["HTNK", "E2"]);
        let d = d.unwrap();
        assert_eq!(d["offers"].as_array().unwrap().len(), 3);
        assert_eq!(d["picks"][0]["id"], "t");
        let (_, more) = select(t, &Production::default(), 4, &candidates);
        assert_eq!(more, ["NAWEAP", "HTNK", "E2"]);
    });
}
#[test]
fn outage_recovery_and_denied_or_busy_channels_do_not_compete() {
    let (mut b, mut v) = input(11);
    let offers = [(220, "HTNK"), (232, "HARV")];
    let mut p = Production::default();
    at(&b, &v, false, |t| {
        assert_eq!(select(t, &p, 0, &offers).1, ["HARV"]);
        assert_eq!(select(t, &p, 2, &offers).1, Vec::<String>::new());
        p.submitted(t, &["m".to_owned()]);
        assert!(select(t, &p, 0, &offers).0.is_none());
    });
    at(&b, &v, true, |t| {
        assert!(select(t, &Production::default(), 0, &offers).0.is_none())
    });
    v["production"] = json!([{"type":"HTNK","category":"vehicle","progress":37,"state":"paused"}]);
    at(&b, &v, false, |t| {
        assert!(select(t, &Production::default(), 0, &offers).0.is_none())
    });
    v["production"] = json!([]);
    b.live.remove("HARV");
    at(&b, &v, false, |t| {
        assert!(select(t, &Production::default(), 0, &offers).0.is_none())
    });
}
fn wealth_input(engineer: &str, guard: &str, tank: &str, barracks: &str) -> (Book, Value) {
    let mut book = crate::rules::tests::compile(&format!(
        "[InfantryTypes]\n1={engineer}\n2={guard}\n[VehicleTypes]\n1={tank}\n\
         [BuildingTypes]\n1=CAOILD\n2={barracks}\n3=GAOREP\n\
         [{engineer}]\nEngineer=yes\nCost=500\nSpeed=4\nStrength=75\n\
         [{guard}]\nCost=100\nSpeed=4\nStrength=100\n\
         [{tank}]\nCost=900\nSpeed=6\nStrength=300\n\
         [{barracks}]\nFactory=InfantryType\nCost=500\nStrength=500\n\
         [GAOREP]\nCost=100\nStrength=500\n\
         [CAOILD]\nCapturable=yes\nProduceCashStartup=1000\nProduceCashDelay=100\nProduceCashAmount=20\nStrength=500\n"
    ));
    book.build_speed = 700;
    book.multi = 800;
    let (_, mut v) = input(500);
    v["units"] = json!([]);
    v["buildings"] =
        json!([{"id":"b","type":barracks,"category":"building","x":5,"y":5,"health":100}]);
    v["actions"] = json!([
        {"id":"tank","kind":"produce","category":"vehicle","type":tank},
        {"id":"hire","kind":"produce","category":"infantry","type":engineer},
        {"id":"guard","kind":"produce","category":"infantry","type":guard},
        {"id":"ore","kind":"produce","category":"building","type":"GAOREP"}
    ]);
    (book, v)
}

fn wealth_orders(t: &Turn, p: &Production, jobs: usize, danger: bool) -> Vec<String> {
    let mut market = Investment::default();
    market.imminent = danger;
    let mut requests =
        t.w.offers
            .iter()
            .map(|a| {
                Request::from_pair((
                    match text(a, "id") {
                        "ore" => 252,
                        "tank" => 235,
                        "hire" => 231,
                        _ if danger => 248,
                        _ => 200,
                    },
                    text(a, "type"),
                ))
            })
            .collect::<Vec<_>>();
    let mut out = vec![];
    let mut tasks = Activity::default();
    tasks.assessment.oil_jobs = jobs;
    Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), p).suggest(
        t,
        &market,
        &tasks,
        &crate::relay::Requests::default(),
        &mut requests,
        &mut out,
    );
    out.sort_by_key(|row| Reverse(row.0));
    out.into_iter()
        .map(|(_, order)| {
            let Offered(q) = order else { panic!() };
            text(q, "type").to_owned()
        })
        .collect()
}

#[test]
fn the_first_port_can_wait_on_a_redundant_search_but_never_on_a_missing_scout() {
    use crate::memory::{Probe, Question};
    let mut book = crate::rules::tests::compile(
        "[InfantryTypes]\n1=BRUTE\n2=INIT\n[BuildingTypes]\n1=YACNST\n2=YABRCK\n3=YAYARD\n4=CAOILD\n\
         [BRUTE]\nStrength=200\nSpeed=6\nCost=500\nSight=6\n[INIT]\nStrength=75\nSpeed=4\nCost=200\n\
         [YACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n\
         [YABRCK]\nFactory=InfantryType\nStrength=500\n\
         [YAYARD]\nFactory=UnitType\nNaval=yes\nCost=1000\nStrength=800\n\
         [CAOILD]\nCapturable=yes\nProduceCashDelay=100\nProduceCashAmount=20\nStrength=500\n",
    );
    book.build_speed = 700;
    book.multi = 800;
    let (_, mut base) = input(6300);
    base["frame"] = json!(1440);
    base["units"] = json!([{"id":"runner","type":"BRUTE","category":"infantry","x":10,"y":7,"health":100,"capabilities":["march"]}]);
    base["buildings"] = json!([
        {"id":"home","type":"YACNST","category":"building","x":5,"y":5,"health":100},
        {"id":"camp","type":"YABRCK","category":"building","x":8,"y":6,"health":100}
    ]);
    base["actions"] = json!([{"id":"train","kind":"produce","type":"BRUTE","category":"infantry"}]);
    base["production"] =
        json!([{"category":"building","type":"YAYARD","state":"building","progress":65}]);
    base["exploredTerrain"] = json!(
        (0..30)
            .map(|y| json!({"x":0,"y":y,"cells":"00000000000000000000000022200000"}))
            .collect::<Vec<_>>()
    );
    for case in [
        "building",
        "ready",
        "placed",
        "same direction",
        "split",
        "urgent",
        "lost",
        "slow",
        "hurt",
        "held",
        "immobile",
        "paused",
        "queued",
        "no placement",
        "merely offered",
        "home oil",
        "barred",
        "income",
        "alarm",
        "danger",
        "standard",
    ] {
        let mut v = base.clone();
        match case {
            "lost" => v["units"] = json!([]),
            "slow" => v["units"][0]["type"] = json!("INIT"),
            "hurt" => v["units"][0]["health"] = json!(30),
            "immobile" => v["units"][0]["capabilities"] = json!([]),
            "paused" | "queued" => v["production"][0]["state"] = json!(case),
            "ready" | "no placement" => {
                v["production"][0]["progress"] = json!(100);
                v["production"][0]["state"] = json!("ready");
                if case == "ready" {
                    v["actions"].as_array_mut().unwrap().push(json!({"id":"place","kind":"place","type":"YAYARD","category":"building","x":23,"y":7}));
                }
            }
            "placed" => {
                v["production"] = json!([]);
                v["buildings"].as_array_mut().unwrap().push(json!({"id":"port","type":"YAYARD","category":"building","x":23,"y":7,"health":100}));
            }
            "merely offered" => {
                v["production"] = json!([]);
                v["actions"].as_array_mut().unwrap().push(
                    json!({"id":"dock","kind":"produce","type":"YAYARD","category":"building"}),
                );
            }
            "income" => v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"oil","type":"CAOILD","category":"building","x":3,"y":4,"health":100}),
            ),
            _ => {}
        }
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        map.atlas.unsettled = true;
        map.atlas.islets.push(Cell(29, 5));
        if case == "home oil" {
            map.atlas.wells.push(Cell(7, 5));
        }
        if case == "barred" {
            map.atlas.barred.push(Cell(29, 5));
        }
        let ids = Registry::default().advance(&w, &book);
        let mut policy = Policy::default();
        if case != "standard" {
            policy.mode = crate::options::MatchMode::Megawealth;
        }
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive = Default::default();
        if matches!(case, "same direction" | "split" | "urgent") {
            let other = if case == "split" {
                Cell(7, 26)
            } else {
                Cell(22, 7)
            };
            for at in [Cell(19, 7), other] {
                intel.knowledge.probes.push(Probe {
                    at,
                    question: if case == "urgent" {
                        Question::Landing
                    } else {
                        Question::Economy
                    },
                    priority: 30,
                });
            }
        }
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            book: &book,
            intel: &intel,
            policy,
        };
        let mut p = Production::default();
        p.observe(&t);
        let mut a = Activity::default();
        if case == "held" {
            a.occupied.insert(ids.id(w.units[0]));
        }
        if case == "alarm" {
            a.rear_alarm = Some(w.home);
        }
        let defer = matches!(case, "building" | "ready" | "placed" | "same direction");
        assert!(
            crate::fronts::request(&t, &a, &p, false).is_some(),
            "{case}"
        );
        assert_eq!(
            Request::scout(&t, &a, &p, case == "danger").is_none(),
            defer,
            "{case}"
        );
        if case == "building" {
            // A different buyer can still nominate the very same infantry.
            assert_eq!(select(&t, &p, 0, &[(239, "BRUTE")]).1, ["BRUTE"]);
        }
    }
}

#[test]
fn only_a_usable_first_oil_crossing_can_postpone_the_factory_or_hold_a_wage() {
    let mut b = crate::rules::tests::compile(
        "[BuildingTypes]\n1=YACNST\n2=YABRCK\n3=YAWEAP\n4=YAYARD\n5=NAPSIS\n\
        [NAPSIS]\nRadar=yes\nCost=1000\nPower=-50\nStrength=1000\n\
        [InfantryTypes]\n1=YENGINEER\n2=INIT\n[VehicleTypes]\n1=YHVR\n\
        [YACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n\
        [YABRCK]\nFactory=InfantryType\nStrength=500\n\
        [YAWEAP]\nFactory=UnitType\nCost=2000\nStrength=500\n\
        [YAYARD]\nFactory=UnitType\nNaval=yes\nCost=1000\nStrength=800\n\
        [YENGINEER]\nStrength=75\nCost=500\nSpeed=4\nEngineer=yes\n\
        [INIT]\nStrength=75\nCost=100\nSpeed=4\n\
        [YHVR]\nStrength=300\nCost=900\nSpeed=7\nPassengers=12\nNaval=yes\nSpeedType=Hover\nMovementZone=AmphibiousDestroyer\n",
    );
    b.build_speed = 700;
    b.multi = 800;
    let (_, mut v) = input(8900);
    v["units"] = json!([]);
    v["buildings"] = json!([
        {"id":"home","type":"YACNST","category":"building","x":5,"y":5,"health":100},
        {"id":"camp","type":"YABRCK","category":"building","x":8,"y":6,"health":100}
    ]);
    v["rally"] = json!([5, 5]);
    v["exploredTerrain"] = json!(
        (0..12)
            .map(|y| json!({"x":0,"y":y,"cells":"0000000000002220000000"}))
            .collect::<Vec<_>>()
    );
    v["actions"] = json!([
        {"id":"hire","kind":"produce","category":"infantry","type":"YENGINEER"},
        {"id":"f","kind":"produce","category":"building","type":"YAWEAP"}
    ]);
    let orders = |v: &Value, case: &str, bids: &[(u8, &str)]| {
        let w = World::read(v).unwrap();
        let mut g = Geography::default();
        g.update(&w);
        g.atlas.islets.push(Cell(16, 5));
        if case == "barred" {
            g.atlas.barred.push(Cell(16, 5));
        }
        let ids = Registry::default().advance(&w, &b);
        let policy = Policy {
            mode: crate::options::MatchMode::Megawealth,
            ..Policy::default()
        };
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.local_pressure = i64::from(case == "alarm");
        let t = Turn {
            w: &w,
            map: &g,
            ids: &ids,
            book: &b,
            intel: &intel,
            policy,
        };
        let mut p = Production::default();
        p.observe(&t);
        select(&t, &p, 0, bids).1
    };
    let works = [(240, "YAWEAP"), (225, "YAYARD")];
    // A listed but locked dock (e.g. pending a prerequisite) cannot stall its unlock.
    assert_eq!(orders(&v, "locked", &works), ["YAWEAP"]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"port","kind":"produce","category":"building","type":"YAYARD"}));
    assert_eq!(orders(&v, "not nominated", &works[..1]), ["YAWEAP"]);
    assert_eq!(orders(&v, "open", &works), ["YAYARD"]);
    assert_eq!(orders(&v, "barred", &works), ["YAWEAP"]);
    // The first mobile sighting may reveal a broad coast only after the
    // factory is available. Keep that line free briefly, but never buy an
    // unapproved port, fund a stalled survey, or ignore a home alarm.
    let mut scouting = v.clone();
    scouting["exploredTerrain"]
        .as_array_mut()
        .unwrap()
        .truncate(8);
    scouting["frame"] = json!(720);
    scouting["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"search","kind":"produce","category":"infantry","type":"INIT"}));
    let scouting_bids = [(240, "YAWEAP"), (221, "INIT")];
    assert_eq!(orders(&scouting, "looking", &scouting_bids), ["INIT"]);
    assert_eq!(orders(&scouting, "no scout", &works[..1]), ["YAWEAP"]);
    assert!(orders(&scouting, "alarm", &scouting_bids).contains(&"YAWEAP".to_string()));
    assert!(orders(&scouting, "barred", &scouting_bids).contains(&"YAWEAP".to_string()));
    scouting["frame"] = json!(2880);
    assert!(orders(&scouting, "stalled", &scouting_bids).contains(&"YAWEAP".to_string()));
    let mut industrial = v.clone();
    industrial["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"works","type":"YAWEAP","category":"building","x":3,"y":7,"health":100}));
    industrial["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"radar","kind":"produce","category":"building","type":"NAPSIS"}));
    assert_eq!(
        orders(
            &industrial,
            "dock before radar",
            &[(234, "NAPSIS"), (225, "YAYARD")]
        ),
        ["YAYARD"]
    );
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"dock","type":"YAYARD","category":"building","x":12,"y":7,"health":100}));
    v["actions"].as_array_mut().unwrap().pop();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"ship","kind":"produce","category":"naval","type":"YHVR"}));
    v["economy"]["credits"] = json!(3400);
    let bids = [(240, "YAWEAP"), (233, "YHVR")];
    let mut simultaneous = orders(&v, "both lanes", &bids);
    simultaneous.sort();
    assert_eq!(simultaneous, ["YAWEAP", "YHVR"]);
    v["economy"]["credits"] = json!(3399);
    assert_eq!(orders(&v, "first boat", &bids), ["YHVR"]);
    v["economy"]["credits"] = json!(900);
    assert_eq!(orders(&v, "last boat", &[(233, "YHVR")]), ["YHVR"]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"guard","kind":"produce","category":"infantry","type":"INIT"}));
    let crew = [(238, "YENGINEER"), (200, "INIT")];
    v["economy"]["credits"] = json!(1400);
    let simultaneous = [(233, "YHVR"), (200, "INIT")];
    assert_eq!(orders(&v, "crew wage", &simultaneous), ["YHVR"]);
    v["frame"] = json!(3616);
    assert_eq!(orders(&v, "late launch", &simultaneous), ["YHVR"]);
    v["frame"] = json!(270);
    v["economy"]["credits"] = json!(700);
    v["production"] = json!([{"category":"naval","type":"YHVR","state":"building","progress":79}]);
    assert!(orders(&v, "building", &crew).is_empty());
    v["production"][0]["state"] = json!("paused");
    assert_eq!(orders(&v, "paused", &crew), ["INIT"]);
    v["production"] = json!([]);
    v["economy"]["credits"] = json!(500);
    v["units"] = json!([{"id":"ferry","type":"YHVR","category":"naval","x":11,"y":5,"health":100,"capabilities":["march"],"occupants":0}]);
    assert!(orders(&v, "arrived", &crew).is_empty());
    assert_eq!(orders(&v, "alarm", &crew), ["INIT"]);
    v["units"][0]["occupants"] = json!(1);
    assert_eq!(orders(&v, "occupied", &crew), ["INIT"]);
    v["units"][0]["occupants"] = json!(0);
    assert!(orders(&v, "clear", &crew).is_empty());
    v["frame"] = json!(3000);
    assert_eq!(orders(&v, "expired", &crew), ["INIT"]);
}

#[test]
fn filtering_the_last_offer_preserves_rejections_and_allows_recovery() {
    let (book, v) = wealth_input("SENGINEER", "E2", "HTNK", "NAHAND");
    at(&book, &v, false, |t| {
        let p = Production::default();
        for record_economy in [false, true] {
            let turn = Turn {
                policy: Policy {
                    mode: crate::options::MatchMode::Megawealth,
                    record_economy,
                    ..t.policy
                },
                ..*t
            };
            let (report, orders) = select(&turn, &p, 2, &[(252, "GAOREP")]);
            assert!(orders.is_empty());
            assert_eq!(
                report,
                record_economy
                    .then(|| json!({"rejected":[["GAOREP","wealth"]],"offers":[],"picks":[]})),
                "record_economy={record_economy}"
            );
            let (_, orders) = select(&turn, &p, 2, &[(252, "GAOREP"), (200, "E2")]);
            assert_eq!(orders, ["E2"], "record_economy={record_economy}");
        }
    });
}

#[test]
fn wealth_reserve_prices_the_three_houses_and_releases_after_loss() {
    for (engineer, guard, tank, barracks) in [
        ("ENGINEER", "E1", "MTNK", "GAPILE"),
        ("SENGINEER", "E2", "HTNK", "NAHAND"),
        ("YENGINEER", "INIT", "LTNK", "YABRCK"),
    ] {
        let (book, base) = wealth_input(engineer, guard, tank, barracks);
        for (case, cash, jobs, income, danger, expected) in [
            ("empty", 0, 1, false, false, vec![]),
            ("short", 499, 1, false, false, vec![guard]),
            ("first", 500, 1, false, false, vec![engineer]),
            ("race", 1400, 2, false, false, vec![engineer, tank]),
            ("fog", 500, 0, false, false, vec![guard]),
            ("defend", 500, 1, false, true, vec![guard]),
            ("save", 500, 0, true, false, vec![]),
            ("resume", 900, 0, true, false, vec![tank]),
            ("lost", 500, 0, false, false, vec![guard]),
            ("reclaim", 500, 1, false, false, vec![engineer]),
        ] {
            let mut v = base.clone();
            v["economy"]["credits"] = json!(cash);
            if income {
                v["buildings"].as_array_mut().unwrap().push(json!({"id":"oil","type":"CAOILD","category":"building","x":8,"y":5,"health":100}));
            }
            at(&book, &v, false, |t| {
                let t = Turn {
                    policy: Policy {
                        mode: crate::options::MatchMode::Megawealth,
                        ..t.policy
                    },
                    ..*t
                };
                assert_eq!(
                    wealth_orders(&t, &Production::default(), jobs, danger),
                    expected,
                    "{case} {engineer} cash={cash} jobs={jobs} income={income} danger={danger}"
                );
            });
        }
    }
}

#[test]
fn a_naval_screen_can_fund_the_first_site_but_never_borrow_an_oil_payment() {
    let book = crate::rules::tests::compile(
        "[General]\nBuildSpeed=.7\n[BuildingTypes]\n10=NACNST\n11=NAHAND\n12=CAOILD\n13=NAFLAK\n14=NABNKR\n\
         [NACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=800\n\
         [NAHAND]\nFactory=InfantryType\nStrength=400\n\
         [CAOILD]\nCapturable=yes\nProduceCashDelay=80\nProduceCashAmount=40\nStrength=500\n\
         [NAFLAK]\nIsBaseDefense=yes\nTechLevel=1\nPower=-40\nCost=900\nStrength=500\nPrimary=Flak\n\
         [NABNKR]\nIsBaseDefense=yes\nCost=400\nStrength=500\n\
         [InfantryTypes]\n10=E2\n[E2]\nCost=120\nSpeed=4\nStrength=100\nPrimary=Gun\n\
         [VehicleTypes]\n10=SUB\n11=SAPC\n[SUB]\nNaval=yes\nStrength=500\nSpeed=5\n\
         [SAPC]\nNaval=yes\nPassengers=8\nStrength=300\nSpeed=7",
    );
    let ordinary = &["E2", "NABNKR"][..];
    for (case, cash, expected) in [
        ("screen", 899, &[][..]),
        ("exact", 900, &["NAFLAK"]),
        ("surplus", 1020, &["E2", "NAFLAK"]),
        ("transport", 899, ordinary),
        ("distant", 899, ordinary),
        ("early", 899, ordinary),
        ("lost oil", 899, ordinary),
        ("no power", 899, ordinary),
        ("landing", 899, ordinary),
        ("pair", 899, ordinary),
        ("empty pair", 899, &[]),
        ("no offer", 899, ordinary),
        ("covered", 899, ordinary),
        ("busy", 899, &["E2"]),
        ("under fire", 899, ordinary),
        ("under fire funded", 900, &["NAFLAK"]),
    ] {
        let (_, mut v) = input(cash);
        v["units"] = json!([]);
        v["buildings"] = json!([
            {"id":"hq","type":"NACNST","category":"building","x":5,"y":5,"health":100},
            {"id":"camp","type":"NAHAND","category":"building","x":7,"y":5,"health":100},
            {"id":"oil","type":"CAOILD","category":"building","x":9,"y":6,"health":100}
        ]);
        v["enemies"] = json!([{"id":"ship","type":"SUB","category":"naval","x":18,"y":5,"health":100,"owner":"red"}]);
        v["actions"] = json!([
            {"id":"guard","kind":"produce","category":"infantry","type":"E2"},
            {"id":"gun","kind":"produce","category":"defense","type":"NABNKR"},
            {"id":"site","kind":"produce","category":"defense","type":"NAFLAK"}
        ]);
        match case {
            "transport" => v["enemies"][0]["type"] = json!("SAPC"),
            "distant" => v["enemies"][0]["x"] = json!(72),
            "lost oil" => v["buildings"][2]["health"] = json!(0),
            "no power" => v["economy"]["powerOutput"] = json!(60),
            "landing" => v["enemies"].as_array_mut().unwrap().push(json!({"id":"foe","type":"E2","category":"infantry","x":9,"y":5,"health":100,"owner":"red"})),
            "pair" | "empty pair" => {
                v["exploredTerrain"] = json!([{"x":17,"y":6,"cells":"ii"}]);
                let cargo = i32::from(case == "pair");
                v["enemies"].as_array_mut().unwrap().extend((0..2).map(|i|
                    json!({"id":format!("boat{i}"),"type":"SAPC","category":"naval",
                        "x":17+i,"y":6,"owner":"red","health":100,"occupants":cargo})));
            }
            "covered" => v["buildings"].as_array_mut().unwrap().push(json!({"id":"post","type":"NAFLAK","category":"defense","x":6,"y":6,"health":100})),
            "no offer" => { v["actions"].as_array_mut().unwrap().pop(); }
            "busy" => v["production"] = json!([{"type":"NABNKR","category":"defense","state":"paused","progress":50}]),
            _ => {}
        }
        at(&book, &v, false, |base| {
            let policy = Policy {
                mode: crate::options::MatchMode::Megawealth,
                ..base.policy
            };
            let mut intel = Intel::read(base.w, &book, policy);
            intel.directive.country = crate::campaign::Country::Russia;
            intel.directive.opening = crate::campaign::Opening::Island;
            intel.knowledge.siege_eta = Some(if case == "early" { 8_000 } else { 500 });
            if case.starts_with("under fire") {
                intel
                    .knowledge
                    .doubts
                    .entry("red".into())
                    .or_default()
                    .sieges = 1;
            }
            let mut map = Geography::default();
            map.update(base.w);
            let t = Turn {
                policy,
                map: &map,
                intel: &intel,
                ..*base
            };
            let mut p = Production::default();
            p.observe(&t);
            let mut bids = vec![
                Request::from_pair((248, "E2")),
                Request::from_pair((226, "NABNKR")),
            ];
            bids.extend(flak::requests(&t, &p).into_iter().map(Request::from_pair));
            let mut m = Investment::default();
            m.imminent = true;
            let mut out = vec![];
            Offers::read(t.w, EconomyPolicy::read(&policy.knobs), &p).suggest(
                &t,
                &m,
                &Activity::default(),
                &crate::relay::Requests::default(),
                &mut bids,
                &mut out,
            );
            let mut chosen = out
                .iter()
                .map(|(_, intent)| {
                    let Offered(a) = intent else { panic!() };
                    text(a, "type")
                })
                .collect::<Vec<_>>();
            chosen.sort_unstable();
            assert_eq!(chosen, expected, "{case} cash={cash}");
        });
    }
}

#[test]
fn a_short_wait_for_the_second_interceptor_only_delays_ground_armor() {
    let book = crate::rules::tests::compile(
        "[General]\nBuildSpeed=.7\n[BuildingTypes]\n10=NACNST\n11=CAOILD\n12=NAFLAK\n13=NAWEAP\n\
         [NACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=800\n\
         [NAWEAP]\nFactory=UnitType\nStrength=1000\n\
         [CAOILD]\nCapturable=yes\nProduceCashDelay=100\nProduceCashAmount=20\nStrength=500\n\
         [NAFLAK]\nIsBaseDefense=yes\nTechLevel=1\nPower=-40\nCost=1000\nStrength=500\nPrimary=Flak\n\
         [InfantryTypes]\n10=E2\n[E2]\nCost=100\nSpeed=4\nStrength=100\nPrimary=Gun\n\
         [VehicleTypes]\n10=HTNK\n11=HTK\n12=SUB\n\
         [HTNK]\nCost=900\nStrength=400\nSpeed=5\nPrimary=Gun\n\
         [HTK]\nCost=500\nStrength=200\nSpeed=8\nPrimary=Gun\nSecondary=Flak\n\
         [SUB]\nNaval=yes\nCost=900\nStrength=500\nSpeed=5\nPrimary=Gun",
    );
    for (case, expected) in [
        ("tank first", ""),
        ("tank last", ""),
        ("low yield", "HTNK"),
        ("no siege", "HTNK"),
        ("no gun", "HTNK"),
        ("no current", "HTNK"),
        ("offline", "HTNK"),
        ("incoming", "HTNK"),
        ("shore", "HTNK"),
        ("funded", "NAFLAK"),
        ("mobile", "HTK"),
        ("ship", "SUB"),
    ] {
        let (_, mut v) = input(if case == "funded" { 1000 } else { 900 });
        v["units"] = json!([]);
        v["buildings"] = json!([
            {"id":"hq","type":"NACNST","category":"building","x":5,"y":5,"health":100},
            {"id":"factory","type":"NAWEAP","category":"building","x":7,"y":5,"health":100},
            {"id":"oil","type":"CAOILD","category":"building","x":9,"y":6,"health":100},
            {"id":"post","type":"NAFLAK","category":"building","x":6,"y":6,"health":100}
        ]);
        let (unit, cat) = match case {
            "mobile" => ("HTK", "vehicle"),
            "ship" => ("SUB", "naval"),
            _ => ("HTNK", "vehicle"),
        };
        v["actions"] = json!([
            {"id":"u","kind":"produce","category":cat,"type":unit},
            {"id":"site","kind":"produce","category":"defense","type":"NAFLAK"}
        ]);
        match case {
            "no gun" => {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            "no current" => v["economy"]["powerOutput"] = json!(60),
            "offline" => v["buildings"][3]["online"] = json!(false),
            "incoming" => {
                v["enemies"] = json!([{"id":"missile","type":"DMISL","category":"aircraft","x":15,"y":5,"health":100,"owner":"red"}])
            }
            "shore" => {
                v["enemies"] = json!([{"id":"foe","type":"E2","category":"infantry","x":9,"y":5,"health":100,"owner":"red"}])
            }
            _ => {}
        }
        at(&book, &v, false, |base| {
            let policy = Policy {
                mode: crate::options::MatchMode::Megawealth,
                ..base.policy
            };
            let mut intel = Intel::read(base.w, &book, policy);
            if case != "no siege" {
                intel
                    .knowledge
                    .doubts
                    .entry("red".into())
                    .or_default()
                    .sieges = 1;
            }
            let t = Turn {
                policy,
                intel: &intel,
                ..*base
            };
            let mut p = Production::default();
            p.observe(&t);
            let mut bids = vec![Request::from_pair((
                if case == "tank first" { 246 } else { 240 },
                unit,
            ))];
            bids.extend(flak::requests(&t, &p).into_iter().map(Request::from_pair));
            let mut a = Activity::default();
            a.outlook.oils = if case == "low yield" { 60 } else { 720 };
            let mut out = vec![];
            Offers::read(t.w, EconomyPolicy::read(&policy.knobs), &p).suggest(
                &t,
                &Investment::default(),
                &a,
                &crate::relay::Requests::default(),
                &mut bids,
                &mut out,
            );
            let chosen = out
                .iter()
                .map(|(_, order)| {
                    let Offered(q) = order else { panic!() };
                    text(q, "type")
                })
                .collect::<Vec<_>>();
            assert_eq!(chosen.join(" "), expected, "{case}");
        });
    }
}

#[test]
fn wealth_reserve_does_not_repeat_staff_or_spend_pending_cash() {
    let (book, base) = wealth_input("SENGINEER", "E2", "HTNK", "NAHAND");
    for case in ["staff", "queue", "pending", "committed", "missing_offer"] {
        let mut v = base.clone();
        match case {
            "staff" => {
                v["units"] = json!([{"id":"u","type":"SENGINEER","category":"infantry","x":6,"y":5,"health":100}])
            }
            "queue" => {
                v["production"] = json!([{"type":"SENGINEER","category":"infantry","state":"paused","progress":30}])
            }
            "missing_offer" => {
                v["actions"].as_array_mut().unwrap().remove(1);
            }
            _ => {}
        }
        at(&book, &v, false, |t| {
            let t = Turn {
                policy: Policy {
                    mode: crate::options::MatchMode::Megawealth,
                    ..t.policy
                },
                ..*t
            };
            let mut p = Production::default();
            if case == "pending" {
                p.submitted(&t, &["hire".to_owned()]);
            } else if case == "committed" {
                p.submitted(&t, &["tank".to_owned()]);
            }
            let orders = wealth_orders(&t, &p, 1, false);
            assert!(
                !orders.iter().any(|c| c == "SENGINEER"),
                "{case} {orders:?}"
            );
            if matches!(case, "committed" | "pending" | "queue") {
                assert!(orders.is_empty(), "{case} {orders:?}");
            }
        });
    }
}

#[test]
fn shortfall_recovers_only_after_cash_and_an_offer_reappear() {
    let (b, mut v) = input(0);
    for (cash, expect) in [(0, false), (100, false), (900, true)] {
        v["economy"]["credits"] = cash.into();
        at(&b, &v, false, |t| {
            let (d, orders) = select(
                t,
                &Production::default(),
                2,
                &[(220, "HTNK"), (242, "AMCV")],
            );
            assert!(d.is_some());
            assert_eq!(orders.len(), usize::from(expect));
        });
    }
}
#[test]
fn shore_policy_releases_armor_without_a_crossing_offer() {
    let (b, mut v) = input(5000);
    for (phase, offer, expected) in [
        ("stranded", false, true),
        ("yard available", true, false),
        ("lost yard", false, true),
    ] {
        v["actions"].as_array_mut().unwrap().truncate(4);
        if offer {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"dock","category":"building","kind":"produce","type":"NAYARD"}));
        }
        at(&b, &v, false, |t| {
            let policy = Policy {
                sealed: true,
                ..t.policy
            };
            let mut intel = Intel::read(t.w, t.book, policy);
            intel.directive.opening = crate::campaign::Opening::Island;
            let t = Turn {
                policy,
                intel: &intel,
                ..*t
            };
            assert!(harbour::active(&t));
            assert_eq!(
                harbour::keeps(&t, &Investment::default(), &Default::default(), "HTNK"),
                expected,
                "{phase}"
            );
        });
    }
}

#[test]
fn unpriced_offer_respects_the_configured_urgency_threshold() {
    let (mut b, v) = input(5000);
    b.live.remove("HARV");
    at(&b, &v, false, |t| {
        let mut policy =
            Options::parse(["--tune", "economy.allocate_urgent_priority=240"].map(Into::into))
                .unwrap()
                .policy;
        policy.record_economy = true;
        let t = Turn { policy, ..*t };
        for (priority, expected) in [(235, vec!["HTNK"]), (240, vec![]), (239, vec!["HTNK"])] {
            let (_, orders) = select(
                &t,
                &Production::default(),
                2,
                &[(priority, "HARV"), (220, "HTNK")],
            );
            assert_eq!(orders, expected, "priority={priority}");
        }
    });
}

#[test]
fn changing_the_scheduler_only_submits_valid_current_offers() {
    let (b, v) = input(5000);
    at(&b, &v, false, |t| {
        let req = [(212, "HTNK"), (211, "E2")];
        let solve = |scheduler| {
            let mut policy = t.policy;
            policy.algorithms.production = scheduler;
            select(&Turn { policy, ..*t }, &Production::default(), 2, &req).1
        };
        assert_eq!(
            solve(|p| {
                assert_eq!(p.items.len(), 2);
                Some(production::Plan {
                    actions: vec![
                        production::Pick {
                            number: 1,
                            start: 0,
                        },
                        production::Pick {
                            number: 0,
                            start: 384,
                        },
                    ],
                    ..Default::default()
                })
            }),
            ["E2"]
        );
        assert!(
            solve(|_| Some(production::Plan {
                actions: vec![
                    production::Pick {
                        number: 0,
                        start: 0
                    },
                    production::Pick {
                        number: 999,
                        start: 0
                    }
                ],
                ..Default::default()
            }))
            .is_empty()
        );
        assert_eq!(solve(t.policy.algorithms.production), ["HTNK", "E2"]);
    });
}
