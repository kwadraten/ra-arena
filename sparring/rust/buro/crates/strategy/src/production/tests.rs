use super::*;
mod responses;
fn bank(credits: i32) -> Ledger {
    Ledger {
        cash: [credits; 8],
        reserve: 0,
        terms: Terms::Forecast,
    }
}
fn unit(lane: usize, value: i32) -> Item {
    Item {
        lane,
        cost: 900,
        cycle: 10,
        duration: 540,
        worth: value,
        ..Default::default()
    }
}
#[test]
fn native_stage_payment_and_the_last_free_stage() {
    for n in [1, 52, 53, 54, 98, 500, 900, 1400, 100000] {
        let mut cash = n;
        for k in 0..53 {
            assert_eq!(unpaid(n, k), cash, "{n} / {k}");
            cash -= cash / (53 - k as i32);
        }
        assert_eq!(unpaid(n, 53), 0);
        assert_eq!(unpaid(n, 54), 0);
    }
}
#[test]
fn two_lanes_are_staggered_only_when_their_bills_overlap() {
    let a = unit(0, 800);
    let b = unit(1, 380);
    let l = Ledger {
        cash: [20, 120, 340, 810, 1545, 1800, 1800, 1800],
        reserve: 0,
        terms: Terms::Forecast,
    };
    let p = schedule(l, &[a, b]).unwrap();
    assert_eq!(
        p.actions,
        vec![
            Pick {
                number: 0,
                start: 0
            },
            Pick {
                number: 1,
                start: 384
            }
        ],
        "{p:?}"
    );
    assert!(p.net.iter().all(|&x| x >= 0));
    // At 768f the first is fully paid and the other owes 645 by then.
    let mut short = l;
    short.cash[4] = 1500;
    assert_eq!(schedule(short, &[a, b]).unwrap().actions[1].start, 768);
    let rich = schedule(bank(1800), &[a, b]).unwrap();
    assert!(rich.actions.len() == 2 && rich.actions.iter().all(|a| a.start == 0));
    let poor = schedule(bank(150), &[a, b]).unwrap();
    assert!(poor.actions.is_empty());
}
#[test]
fn reserve_can_be_released_by_the_matching_project() {
    let l = Ledger {
        reserve: 1000,
        ..bank(1200)
    };
    let q = unit(0, 390);
    assert!(schedule(l, &[q]).unwrap().actions.is_empty());
    let mcv = Item { release: 900, ..q };
    assert_eq!(
        schedule(l, &[q, mcv]).unwrap().actions,
        vec![Pick {
            number: 1,
            start: 0
        }]
    );
}
#[test]
fn finite_stock_income_does_not_arrive_before_delivery_or_sustain_an_empty_mine() {
    let truck = Item {
        income: 1200,
        stock: 1300,
        ..unit(2, 60)
    };
    assert_eq!(truck.earned(540), 0);
    assert_eq!(truck.earned(600), 60);
    assert_eq!(truck.earned(4000), 1300);
    let tank = unit(2, 540);
    let p = schedule(bank(1200), &[tank, truck]).unwrap();
    assert_eq!(p.actions[0].number, 1);
    assert_eq!(
        schedule(bank(1200), &[tank, Item { stock: 0, ..truck }])
            .unwrap()
            .actions[0]
            .number,
        0
    );
}
#[test]
fn emergencies_survive_and_invalid_inputs_fail_closed() {
    let a = Item {
        required: true,
        ..unit(1, -500)
    };
    assert_eq!(
        schedule(bank(0), &[a, unit(1, 2000)]).unwrap().actions,
        vec![Pick {
            number: 0,
            start: 0
        }]
    );
    assert!(schedule(bank(1000), &[Item { cycle: 0, ..a }]).is_none());
    assert!(schedule(bank(1000), &[a; 5]).is_none());
    assert!(schedule(bank(1000), &[Item { lane: LANES, ..a }]).is_none());
}
#[test]
fn full_queue_search_is_deterministic_and_bounded() {
    let input = (0..LANES * PER_LANE)
        .map(|i| unit(i % LANES, 250 + i as i32))
        .collect::<Vec<_>>();
    let a = schedule(bank(3200), &input).unwrap();
    assert_eq!(schedule(bank(3200), &input), Some(a.clone()));
    assert!(a.evaluations <= LANES * PER_LANE * beam::WIDTH * START.len() && a.pruned > 0);
    assert!(a.actions.len() <= 3);
}

#[test]
fn refinery_and_truck_share_one_forecast_even_if_admission_order_changes() {
    let refinery = Item {
        income: 1200,
        stock: 900,
        ..unit(0, 700)
    };
    let truck = Item {
        income: 800,
        stock: 1050,
        duration: 720,
        ..unit(1, 600)
    };
    for pair in [[refinery, truck], [truck, refinery]] {
        let p = schedule(bank(1800), &pair).unwrap();
        assert!(p.actions.len() == 2 && p.actions.iter().all(|k| k.start == 0));
        for (i, &date) in DATES.iter().enumerate() {
            assert_eq!(
                p.net[i],
                1800 - refinery.paid(date) - truck.paid(date)
                    + refinery.earned(date).max(truck.earned(date))
            );
        }
        assert_eq!(p.net[7], 1050);
    }
}

#[test]
fn cash_terms_never_borrow_or_spend_a_protected_wage() {
    let mut escort = unit(1, 1800);
    escort.required = true;
    let mut hire = unit(2, 2400);
    hire.cost = 500;
    hire.release = 500;
    hire.required = true;
    for (credits, orders) in [(499, 0), (500, 1), (1399, 1), (1400, 2)] {
        let l = Ledger {
            terms: Terms::Cash,
            reserve: 500,
            ..bank(credits)
        };
        let plan = schedule(l, &[escort, hire]).unwrap();
        assert_eq!(plan.actions.len(), orders, "{credits}");
        assert!(plan.net.iter().all(|v| *v >= 0));
        assert!(plan.actions.iter().all(|q| q.start == 0));
        if orders == 1 {
            assert_eq!(plan.actions[0].number, 1);
        }
    }
}
#[test]
fn immediate_uses_the_same_reservations_but_never_defers() {
    let budget = Ledger {
        terms: Terms::Immediate,
        cash: [20, 120, 340, 810, 1545, 1800, 1800, 1800],
        reserve: 0,
    };
    let plan = schedule(budget, &[unit(0, 800), unit(1, 380)]).unwrap();
    assert_eq!(
        plan.actions,
        vec![Pick {
            number: 0,
            start: 0
        }]
    );
}

#[test]
fn replacement_orders_must_survive_the_real_ledger() {
    let mut money = Ledger {
        terms: Terms::Cash,
        reserve: 100,
        ..bank(999)
    };
    let items = [unit(2, 800), unit(2, 1100)];
    let first: Scheduler = |_| {
        Some(Plan {
            actions: vec![Pick {
                number: 0,
                start: 0,
            }],
            net: [i64::MAX; DATES.len()],
            ..Plan::default()
        })
    };
    assert!(money.solve(first, &items).is_none());
    money.cash.fill(1000);
    assert_eq!(money.solve(first, &items).unwrap().net, [100; DATES.len()]);
    for solver in [
        (|_| {
            Some(Plan {
                actions: vec![Pick {
                    number: 0,
                    start: 384,
                }],
                ..Default::default()
            })
        }) as Scheduler,
        |_| {
            Some(Plan {
                actions: vec![Pick {
                    number: usize::MAX,
                    start: 0,
                }],
                ..Default::default()
            })
        },
        |_| {
            Some(Plan {
                actions: vec![
                    Pick {
                        number: 0,
                        start: 0,
                    },
                    Pick {
                        number: 1,
                        start: 0,
                    },
                ],
                ..Default::default()
            })
        },
    ] {
        assert!(money.solve(solver, &items).is_none());
    }
    let urgent = [
        items[0],
        Item {
            required: true,
            ..items[1]
        },
    ];
    assert!(money.solve(first, &urgent).is_none());
    assert_eq!(money.solve(beam, &urgent).unwrap().actions[0].number, 1);
}

#[test]
fn a_different_search_can_price_its_own_candidates() {
    fn cheapest_legal(p: &Problem<'_>) -> Option<Plan> {
        p.items
            .iter()
            .enumerate()
            .filter_map(|(number, item)| {
                let actions = vec![Pick { number, start: 0 }];
                p.evaluate(&actions)?;
                Some((
                    item.cost,
                    Plan {
                        actions,
                        ..Default::default()
                    },
                ))
            })
            .min_by_key(|(cost, _)| *cost)
            .map(|(_, plan)| plan)
    }
    let ledger = Ledger {
        terms: Terms::Cash,
        ..bank(900)
    };
    let items = [(0, 950), (1, 650), (0, 800)].map(|(lane, cost)| Item {
        cost,
        ..unit(lane, 1000)
    });
    let p = ledger.solve(cheapest_legal, &items).unwrap();
    assert_eq!(
        p.actions,
        [Pick {
            number: 1,
            start: 0
        }]
    );
    assert_eq!(p.net, [250; DATES.len()]);
    assert!(ledger.solve(cheapest_legal, &items[..1]).is_none());
}
