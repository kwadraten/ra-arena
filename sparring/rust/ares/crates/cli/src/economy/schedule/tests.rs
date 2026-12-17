use super::*;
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
        .map(|&(priority, code)| Request {
            priority,
            code: code.to_owned(),
        })
        .collect::<Vec<_>>();
    let mut out = vec![];
    let x = suggest(t, &market, p, &Activity::default(), &mut requests, &mut out);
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
                price(
                    &turn,
                    &m,
                    &Production::default(),
                    &Activity::default(),
                    &Request {
                        priority,
                        code: code.to_owned(),
                    },
                    lane,
                )
                .unwrap()
            };
            let items = [get(220, "HTNK", 1), get(200, "E2", 2)];
            let plan = production::schedule(
                Ledger {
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
