use super::*;
use crate::{geography::Geography, options::Options, rules::tests::compile, tracking::Registry};
fn fleet() -> Fleet {
    Fleet {
        workers: 2,
        docks: 1,
        target: 4,
        stock: 25000,
        period: 1200,
        payload: 800,
        service: 96,
    }
}
fn new_worker() -> Offer {
    Offer {
        code: "HARV",
        price: 1400,
        ready: 900,
        period: 1200,
        ..Default::default()
    }
}
#[test]
fn delivery_cannot_pay_for_construction_or_existing_gross_income() {
    let f = fleet();
    let buy = new_worker();
    assert_eq!(f.income(None, 2099), 1600);
    assert_eq!(f.income(Some(buy), 2099), 1600);
    assert_eq!(f.income(Some(buy), 2100), 2400);
    assert_eq!(f.price(buy).unwrap().margin, [-600, 1000, 2600]);
    assert!(f.price(Offer { ready: 7000, ..buy }).is_none());
    assert!(f.price(Offer { price: 0, ..buy }).is_none());
    assert!(Fleet { stock: 3100, ..f }.price(buy).is_none());
    assert!(Fleet { target: 2, ..f }.price(buy).is_none());
}

#[test]
fn a_pair_of_crews_must_pay_back_the_second_queue_on_the_same_stock() {
    let f = Fleet {
        workers: 1,
        docks: 1,
        target: 4,
        stock: 25000,
        period: 917,
        payload: 500,
        service: 917,
    };
    let depot = Offer {
        code: "YAREFN",
        price: 1750,
        ready: 1344,
        period: 917,
        depot: true,
        ..Default::default()
    };
    let truck = Offer {
        code: "SMIN",
        price: 1750,
        ready: 1192,
        period: 917,
        ..Default::default()
    };
    let paired = f.companion(depot, truck, 4400, 900).unwrap();
    // Additional completed loads at 2400, 4800 and 7200 after buying the depot.
    assert_eq!(paired.margin, [-1250, -250, 1250]);
    assert_eq!(paired.value, 150);
    assert_eq!(f.companion(truck, depot, 4400, 900).unwrap().value, 150);
    for (label, market, free, other) in [
        ("reserve", f, 4399, truck),
        ("thin", Fleet { stock: 7025, ..f }, 4650, truck),
        ("one vacancy", Fleet { target: 2, ..f }, 4650, truck),
        ("same lane", f, 4650, depot),
        (
            "late",
            f,
            4650,
            Offer {
                ready: 6500,
                ..truck
            },
        ),
        (
            "different economy",
            f,
            4650,
            Offer {
                code: "HARV",
                ..truck
            },
        ),
    ] {
        assert!(
            market.companion(depot, other, free, 900).is_none(),
            "{label}"
        );
    }
}

#[test]
fn a_second_dock_can_break_a_real_queue_but_cannot_duplicate_ore() {
    let f = Fleet {
        service: 600,
        ..fleet()
    };
    let extra = Offer {
        depot: true,
        ..new_worker()
    };
    assert!(f.price(new_worker()).is_none());
    assert_eq!(f.income(Some(extra), 4800), 8800);
    assert!(f.price(extra).is_some());
    assert_eq!(Fleet { stock: 1000, ..f }.income(Some(extra), 4800), 1000);
    assert_eq!(Fleet { docks: 0, ..f }.income(None, 4800), 0);
    assert_eq!(Fleet { period: 0, ..f }.income(None, 4800), 0);
}

#[test]
fn richness_is_bounded_by_remaining_stock_and_actual_cycle() {
    for (stock, ceiling, want) in [
        (0, 6, 2),
        (1200, 6, 2),
        (11999, 6, 3),
        (18000, 8, 6),
        (75000, 8, 8),
        (99999, 0, 2),
    ] {
        assert_eq!(
            horizon(1200, 1000, 2, stock, ceiling),
            want,
            "{stock} {ceiling}"
        );
    }
    assert_eq!(horizon(0, 1000, 2, 20000, 8), 2);
    assert_eq!(horizon(1200, 0, 2, 20000, 8), 2);
}

#[test]
fn chrono_return_and_independent_slave_crews_follow_the_overlay() {
    assert_eq!(truck_cycle(20, 19, 300, true), 872);
    assert_eq!(truck_cycle(20, 19, 300, false), 1076);
    assert_eq!(truck_cycle(20, 19, 30, true), 536);
    let b = compile(
        "[General]\nHarvestersPerRefinery=4,2,1\n[InfantryTypes]\n9=HAND\n[HAND]\nSlaved=yes\nStorage=3\nSpeed=4\n[BuildingTypes]\n9=YAREFN\n[YAREFN]\nEnslaves=HAND\nSlavesNumber=4\nSlaveReloadRate=24\n",
    );
    assert_eq!(b.harvesters_per_refinery, [4, 2, 1]);
    assert_eq!(mine(&b, 2, 3).unwrap().0, 12);
    let altered = compile(
        "[General]\nHarvestersPerRefinery=0,?,-1\n[BuildingTypes]\n9=YAREFN\n[YAREFN]\nEnslaves=MISS\nSlavesNumber=5",
    );
    assert_eq!(altered.harvesters_per_refinery, [0, 0, 0]);
    assert!(mine(&altered, 2, 3).is_none());
    assert!(mine(&altered, 0, 3).is_none());
}

#[test]
fn slave_clocks_are_per_worker_and_separate_from_truck_loading() {
    let model = |rate: i32, trucks: i32| {
        compile(&format!(
            "[General]\nHarvesterLoadRate={trucks}\n[InfantryTypes]\n9=HAND\n[HAND]\nSlaved=yes\nStorage=3\nSpeed=4\nHarvestRate={rate}\n[BuildingTypes]\n9=YAREFN\n[YAREFN]\nEnslaves=HAND\nSlavesNumber=4\nSlaveReloadRate=24\n"
        ))
    };
    // Four workers each carry three bales. At ten leptons/frame a three-cell
    // walk takes 76 frames. Each worker has its own 24-frame reload timer.
    for trucks in [1, 9] {
        assert_eq!(mine(&model(150, trucks), 2, 3), Some((12, 626, 626)));
        assert_eq!(mine(&model(75, trucks), 2, 3), Some((12, 401, 401)));
    }
    assert_eq!(mine(&model(-1, 2), 2, 3), None);
}

fn proposal(
    disable: bool,
    cash: i32,
    danger: bool,
    stock: i64,
    queued: bool,
    free: bool,
    active: usize,
) -> Option<&'static str> {
    let b = compile(&format!(
        r#"
[General]
HarvestersPerRefinery=2,2,1
[BuildingTypes]
3=NAREFN
4=NACNST
5=NAWEAP
[NACNST]
Factory=BuildingType
[NAWEAP]
Factory=UnitType
[NAREFN]
Cost=2000
Power=-50
DockUnload=yes
NumberOfDocks=1
FreeUnit={}
[HARV]
Cost=1400
Storage=40
Speed=4
Harvester=yes
Dock=NAREFN
"#,
        if free { "HARV" } else { "none" }
    ));
    let mut v = json!({"frame":3904,"tick":244,"rally":[10,10],"economy":{"credits":cash,"powerOutput":150,"powerDrain":85},
        "units":[{"type":"HTNK","category":"vehicle","id":"a","x":5,"y":4},{"type":"HTNK","category":"vehicle","id":"b","x":5,"y":6},
        {"type":"HARV","category":"vehicle","id":"m","x":10,"y":12}],
        "buildings":[{"id":"d","type":"NAREFN","category":"building","x":5,"y":9},
           {"id":"y","type":"NACNST","category":"building","x":10,"y":2},{"id":"w","type":"NAWEAP","category":"building","x":6,"y":3}],
        "actions":[{"kind":"produce","category":"building","type":"NAREFN","id":"r"},{"kind":"produce","category":"vehicle","type":"HARV","id":"m1"}],
        "production":[],"terrain":[],"enemies":[],"neutralBuildings":[]});
    if active == 2 {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"HARV","category":"vehicle","id":"m2","x":11,"y":12}));
    }
    if queued {
        v["production"] = json!([{"category":"building","type":"NAREFN","progress":42}]);
    }
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &b);
    let map = Geography::default();
    let policy = if disable {
        Options::parse(["--ablate", "income-search"].map(Into::into))
            .unwrap()
            .policy
    } else {
        Default::default()
    };
    let intel = Intel::read(&w, &b, policy);
    let turn = Turn {
        w: &w,
        book: &b,
        ids: &ids,
        intel: &intel,
        map: &map,
        policy,
    };
    let mut inv = Investment {
        active,
        imminent: danger,
        ..Default::default()
    };
    inv.reserve.live.push(Field {
        pos: Cell(14, 10),
        cells: 128,
        gems: 0,
    });
    let mut a = Activity::default();
    a.outlook.known = true;
    a.outlook.unit_price = 900;
    a.outlook.rich = true;
    a.outlook.local = stock;
    a.outlook.claim = stock;
    let p = Production::default();
    inv.review_income(&turn, &mut a, &p);
    let selection = inv.income_order();
    inv.imminent = true;
    inv.review_income(&turn, &mut a, &p);
    assert_eq!(inv.income_order(), None);
    selection
}

#[test]
fn a_second_dock_needs_an_actual_free_worker_if_the_first_is_saturated() {
    assert_eq!(
        proposal(false, 4600, false, 20000, false, true, 2),
        Some("NAREFN")
    );
    assert_eq!(proposal(false, 4600, false, 20000, false, false, 2), None);
}

#[test]
fn an_exposed_or_already_funded_mine_cannot_request_another_gift() {
    for (disable, cash, danger, stock, queued, free, want) in [
        (false, 4600, false, 20000, false, true, Some("HARV")),
        (false, 4600, false, 20000, false, false, Some("HARV")),
        (false, 4600, true, 20000, false, true, None),
        (false, 4600, false, 20000, true, true, None),
        (false, 4600, false, 500, false, true, None),
        (true, 4600, false, 20000, false, true, None),
        (false, 150, false, 20000, false, true, None),
    ] {
        assert_eq!(
            proposal(disable, cash, danger, stock, queued, free, 1),
            want,
            "{disable} {cash} {danger} {stock} {queued} {free}"
        );
    }
}
#[test]
fn a_second_field_only_credits_incremental_paid_shipments() {
    use super::circuit::Circuit;
    let remote = Circuit {
        site: Cell(42, 29),
        period: 1800,
        payload: 1600,
        stock: 48000,
    };
    let local = Fleet {
        stock: 3200,
        ..fleet()
    };
    assert!(local.price(new_worker()).is_none());
    let receipt = remote.marginal(local, new_worker()).unwrap();
    assert_eq!(receipt.margin, [-600, 1800, 3400]);
    assert_eq!(receipt.value, 1960);
    for circuit in [
        Circuit {
            stock: 1500,
            ..remote
        },
        Circuit {
            period: 0,
            ..remote
        },
        Circuit {
            period: 7000,
            ..remote
        },
        Circuit {
            payload: 0,
            ..remote
        },
    ] {
        assert!(
            circuit.marginal(local, new_worker()).is_none(),
            "{circuit:?}"
        );
    }
    assert!(
        remote
            .marginal(Fleet { target: 2, ..local }, new_worker())
            .is_none()
    );
    assert!(
        remote
            .marginal(Fleet { docks: 0, ..local }, new_worker())
            .is_none()
    );
    assert!(
        remote
            .marginal(
                local,
                Offer {
                    ready: 6900,
                    ..new_worker()
                }
            )
            .is_none()
    );
}
#[test]
fn distant_mine_uses_a_finite_calendar_and_cannot_pay_itself_from_the_first_trip() {
    let f = Fleet {
        workers: 1,
        period: 2238,
        payload: 1000,
        stock: 6137,
        ..fleet()
    };
    let purchase = Offer {
        period: 2238,
        ready: 900,
        ..new_worker()
    };
    assert_eq!(f.long_dates(), [4476, 6714, 8952]);
    assert!(f.price(purchase).is_none());
    let bid = f.quote(purchase, f.long_dates()).unwrap();
    // 2, 3 and 4 trips from the first truck, 1, 2 and 3 from the second.
    // The final pair of crews would return 7000, but at most 6137 remain.
    assert_eq!(bid.margin, [-400, 600, 737]);
    let short = Fleet { stock: 4000, ..f };
    assert!(short.quote(purchase, short.long_dates()).is_none());
    assert_eq!(
        Fleet {
            period: i32::MAX,
            ..f
        }
        .long_dates(),
        [5400, 8100, 10800]
    );
    assert_eq!(Fleet { period: 1100, ..f }.long_dates(), WINDOWS);
    assert!(f.quote(purchase, f.long_dates()).is_some());
}

#[test]
fn distant_first_mine_needs_a_real_route_and_stock_without_a_nearby_patch() {
    let book = compile(
        "[General]\nHarvestersPerRefinery=2,2,1\n[BuildingTypes]\n3=NAREFN\n4=NACNST\n5=NAWEAP\n[NACNST]\nFactory=BuildingType\n[NAWEAP]\nFactory=UnitType\n[NAREFN]\nCost=2000\nPower=-50\nDockUnload=yes\nNumberOfDocks=1\nFreeUnit=HARV\n[HARV]\nCost=1400\nStorage=40\nSpeed=6\nHarvester=yes\nDock=NAREFN",
    );
    let v = json!({"frame":3232,"tick":202,"rally":[10,10],"economy":{"credits":4600,"powerOutput":300,"powerDrain":50},
    "units":[{"type":"HTNK","id":"t1","x":7,"y":10,"category":"vehicle"},{"type":"HTNK","id":"t2","x":9,"y":10,"category":"vehicle"},{"type":"HARV","id":"r1","x":15,"y":11,"category":"vehicle"}],
    "buildings":[{"type":"NACNST","id":"b1","x":10,"y":10,"category":"building"},{"type":"NAREFN","id":"b2","x":9,"y":9,"category":"building"},{"type":"NAWEAP","id":"b3","x":5,"y":7,"category":"building"}],
    "actions":[{"kind":"produce","category":"vehicle","type":"HARV","id":"miner"}],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[]});
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut map = Geography::default();
    map.atlas.starts = vec![Cell(10, 10), Cell(108, 10)];
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let field = Field {
        pos: Cell(37, 10),
        cells: 75,
        gems: 0,
    };
    map.atlas.fields.push(field);
    map.atlas.bales_by_region.insert(field.pos, (560, 0));
    let rows = (1..20).map(|y| [y, 1, 120, 3, 0]).collect::<Vec<_>>();
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    map.update(&w);
    let intel = Intel::read(&w, &book, Default::default());
    let mut t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        intel: &intel,
        map: &map,
        policy: Default::default(),
    };
    let mut inv = Investment {
        active: 1,
        ..Default::default()
    };
    inv.reserve.live.push(field);
    let p = Production::default();
    let mut a = Activity {
        outlook: crate::macro_budget::Ledger::default().estimate(&t, &inv, &p),
        ..Default::default()
    };
    assert_eq!(a.outlook.local, 0);
    assert_eq!(a.outlook.hauls.len(), 1, "{}", a.outlook.diagnostic());
    let initial = a.outlook.clone();
    for (reason, expect) in [
        ("normal", true),
        ("danger", false),
        ("depleted", false),
        ("detour", false),
        ("no route", false),
        ("disabled", false),
        ("resumed", true),
    ] {
        t.policy = Default::default();
        a.outlook = initial.clone();
        inv.imminent = reason == "danger";
        match reason {
            "depleted" => a.outlook.hauls[0].stock = 1700,
            "detour" => a.outlook.hauls[0].travel = 800,
            "no route" => a.outlook.hauls.clear(),
            "disabled" => {
                t.policy = Options::parse(["--ablate", "long-haul"].map(Into::into))
                    .unwrap()
                    .policy
            }
            _ => {}
        }
        inv.review_income(&t, &mut a, &p);
        assert_eq!(
            inv.income_order(),
            expect.then_some("HARV"),
            "{reason} {:?}",
            inv.growth
        );
        assert!(inv.growth.second.is_none());
        if expect {
            assert_eq!(inv.growth.primary, Some(field.pos));
        }
    }
}

#[test]
fn candidate_and_reference_share_the_same_unloading_slots() {
    let remote = super::circuit::Circuit {
        site: Cell(60, 8),
        period: 1500,
        payload: 800,
        stock: 24000,
    };
    let bottleneck = Fleet {
        service: 1200,
        ..fleet()
    };
    assert!(remote.marginal(bottleneck, new_worker()).is_none());
    assert!(
        remote
            .marginal(
                bottleneck,
                Offer {
                    depot: true,
                    ..new_worker()
                }
            )
            .is_some()
    );
}
