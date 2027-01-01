use super::*;

fn via(root: usize, follow: Option<Item>, value: i32) -> Continuation {
    Continuation {
        root,
        replaces: None,
        follow,
        lag: 32,
        value,
    }
}

fn buy(bank: Ledger, items: &[Item], paths: &[Continuation]) -> Plan {
    bank.solve_with(beam, items, paths).expect("valid input")
}

#[test]
fn urgent_substitutes_keep_the_exact_original_claim_and_start() {
    let old = Item {
        required: true,
        ..unit(1, 1000)
    };
    let new = old;
    let bid = Continuation {
        replaces: Some(0),
        ..via(1, None, 1500)
    };
    let money = bank(900);
    let items = [old, new];
    assert_eq!(buy(money, &items, &[]).actions[0].number, 0);
    assert_eq!(buy(bank(650), &items, &[bid]).actions[0].number, 0);
    let invalid = |_: &Problem<'_>| {
        Some(Plan {
            actions: vec![Pick {
                number: 1,
                start: 0,
            }],
            ..Plan::default()
        })
    };
    assert!(bank(650).solve_with(invalid, &items, &[bid]).is_none());
    assert!(money.solve_with(invalid, &items, &[bid]).is_some());
    assert_eq!(
        buy(money, &items, &[bid]).actions,
        [Pick {
            number: 1,
            start: 0
        }]
    );
    for terms in [Terms::Cash, Terms::Immediate] {
        assert_eq!(
            buy(Ledger { terms, ..money }, &items, &[bid]).actions[0].number,
            0
        );
    }
    let other = Continuation {
        replaces: Some(1),
        root: 2,
        ..bid
    };
    assert_eq!(buy(money, &[old, old, new], &[other]).actions[0].number, 0);
    for bad in [
        Item {
            required: false,
            ..new
        },
        Item { floor: 1, ..new },
        Item { worth: 1001, ..new },
        Item { release: 1, ..new },
        Item { lane: 4, ..new },
        Item { cost: 901, ..new },
        Item {
            duration: 541,
            ..new
        },
        Item { cycle: 9, ..new },
        Item { income: 1, ..new },
    ] {
        assert!(
            money.solve_with(beam, &[old, bad], &[bid]).is_none(),
            "{bad:?}"
        );
    }
    for rejected in [
        Continuation {
            replaces: Some(1),
            ..bid
        },
        Continuation {
            replaces: Some(2),
            ..bid
        },
        Continuation {
            follow: Some(unit(1, 0)),
            ..bid
        },
    ] {
        assert!(money.solve_with(beam, &items, &[rejected]).is_none());
    }
    for scheduler in [
        (|_: &Problem<'_>| Some(Plan::default())) as Scheduler,
        |_| {
            Some(Plan {
                actions: vec![Pick {
                    number: 1,
                    start: 384,
                }],
                ..Default::default()
            })
        },
    ] {
        assert!(money.solve_with(scheduler, &items, &[bid]).is_none());
    }
}

#[test]
fn unlocks_are_scored_only_after_the_second_delivery_and_never_submitted() {
    let radar = unit(0, -40);
    let aircraft = unit(4, 0);
    let direct = unit(0, 120);
    let route = via(0, Some(aircraft), 1600);
    let items = [radar, direct];
    let comparison = buy(bank(1800), &items, &[route]);
    assert_eq!(
        comparison.actions,
        [Pick {
            number: 0,
            start: 0
        }]
    );
    // Two deliveries of 540 frames each, rounded to the next 16-frame observation.
    assert_eq!(
        comparison.delivery,
        Some(Delivery {
            path: 0,
            next_start: Some(544),
            effective: 1120,
            value: 822
        })
    );
    assert_eq!(comparison.net[7], 900, "only executable orders are booked");
    for (kind, amount, protected, terms) in [
        ("short", 1799, 0, Terms::Forecast),
        ("reserved", 1800, 1, Terms::Forecast),
        ("cash", 1800, 0, Terms::Cash),
        ("no forecast", 1800, 0, Terms::Immediate),
    ] {
        let money = Ledger {
            terms,
            reserve: protected,
            ..bank(amount)
        };
        let got = buy(money, &items, &[route]);
        assert_eq!(
            got.actions,
            [Pick {
                number: 1,
                start: 0
            }],
            "{kind}"
        );
        assert_eq!(got.delivery, None, "{kind}");
    }
    let expired = Continuation { lag: 1216, ..route };
    assert_eq!(buy(bank(1800), &items, &[expired]).delivery, None);
    assert_eq!(
        buy(bank(1800), &items, &[]).actions,
        [Pick {
            number: 1,
            start: 0
        }],
        "threat left"
    );
    assert_eq!(
        buy(bank(1800), &items, &[route]),
        comparison,
        "threat returned"
    );
}

#[test]
fn a_rival_production_lane_shifts_the_next_start_and_reprices_the_whole_sequence() {
    let work = Item {
        required: true,
        duration: 800,
        ..unit(4, 10)
    };
    let root = unit(0, -10);
    let both = [root, work];
    let via_plane = via(0, Some(unit(4, 0)), 1700);
    let ample = buy(bank(2700), &both, &[via_plane]);
    let d = ample.delivery.expect("other aircraft finishes at 800");
    assert_eq!((d.next_start, d.effective), (Some(800), 1376));
    let line = via(0, Some(unit(0, 0)), 1700);
    let serial = buy(bank(2700), &both, &[line]);
    assert_eq!(serial.delivery.unwrap().next_start, Some(544));
    let cannot_pay = buy(bank(2699), &both, &[via_plane]);
    assert_eq!(cannot_pay.delivery, None);
    assert_eq!(
        cannot_pay.actions,
        [Pick {
            number: 1,
            start: 0
        }]
    );
    let mut late = bank(2700);
    late.cash[5] = 1900;
    let delayed = buy(late, &both, &[via_plane]);
    assert!(
        delayed.actions.contains(&Pick {
            number: 0,
            start: 768
        }),
        "no borrowing against a late deposit"
    );
    assert_eq!(delayed.delivery.unwrap().next_start, Some(1312));
    let now = [
        Item {
            required: true,
            ..root
        },
        work,
    ];
    assert_eq!(
        buy(late, &now, &[via_plane]).delivery,
        None,
        "an earlier commitment cannot spend a late deposit"
    );
}

#[test]
fn one_counter_is_enough_and_a_competing_queue_can_displace_a_hypothetical_purchase() {
    let radar = unit(0, -20);
    let screen = unit(1, -20);
    let paths = [via(0, Some(unit(4, 0)), 2100), via(1, None, 900)];
    let with_room = buy(bank(3000), &[radar, screen], &paths);
    assert_eq!(
        with_room.actions,
        [Pick {
            number: 0,
            start: 0
        }],
        "never credit two answers to one threat"
    );
    let alone = buy(bank(3000), &[radar], &paths[..1]);
    assert_eq!(alone.value, with_room.value);
    let saved = buy(bank(900), &[radar, screen], &paths);
    assert_eq!(
        saved.actions,
        [Pick {
            number: 1,
            start: 0
        }]
    );
    // The second, optional job scores strongly enough to use the same funds.
    // Its cost must remove the contingent bonus already attached to the radar.
    let required_elsewhere = unit(3, 2400);
    let spent = buy(bank(1800), &[radar, required_elsewhere], &paths[..1]);
    assert_eq!(
        spent.actions,
        [Pick {
            number: 1,
            start: 0
        }]
    );
    assert_eq!(spent.delivery, None);
}

#[test]
fn a_positive_value_is_no_reason_to_borrow_for_an_exposed_recruit() {
    let existing = Ledger {
        cash: [735, 684, 514, 259, -47, -47, -47, -47],
        ..bank(0)
    };
    let recruit = Item {
        lane: 2,
        cost: 500,
        cycle: 5,
        duration: 270,
        worth: 720,
        ..Default::default()
    };
    let safe = buy(existing, &[recruit], &[]);
    assert!(safe.actions.is_empty());
    assert_eq!(safe.net[3], 259);
    let emergency = Item {
        required: true,
        ..recruit
    };
    let forced = buy(existing, &[emergency], &[]);
    assert_eq!(&forced.net[..4], &[708, 576, 164, -241]);
    assert_eq!(
        forced.actions,
        [Pick {
            number: 0,
            start: 0
        }]
    );
    let recovered = buy(bank(500), &[recruit], &[]);
    assert_eq!(recovered.actions, forced.actions);
    assert_eq!(recovered.net[3], 0);
}

#[test]
fn untrusted_and_oversized_projections_cannot_change_the_admission_contract() {
    let q = unit(2, 0);
    let run = |paths: &[Continuation]| bank(3000).solve_with(beam, &[q], paths);
    let ok = via(0, Some(q), 750);
    assert!(run(&[ok; MAX_PATHS]).is_some());
    assert!(run(&[ok; MAX_PATHS + 1]).is_none());
    for path in [
        via(1, None, 1),
        via(0, None, 0),
        Continuation {
            lag: u32::MAX,
            ..ok
        },
    ] {
        assert!(run(&[path]).is_none(), "{path:?}");
    }
    for f in [
        Item {
            required: true,
            ..q
        },
        Item { release: 1, ..q },
        Item { income: 1, ..q },
        Item { stock: 1, ..q },
        Item { worth: 1, ..q },
        Item { floor: 1, ..q },
        Item { lane: LANES, ..q },
    ] {
        assert!(run(&[via(0, Some(f), 1)]).is_none(), "{f:?}");
    }
}

#[test]
fn emergency_permission_does_not_guarantee_a_timely_delivery() {
    let root = Item {
        required: true,
        ..unit(0, 0)
    };
    let mut late = bank(1800);
    late.cash[..4].fill(0);
    let mut unrelated = bank(900);
    unrelated.cash[4..].fill(-100);
    for (reason, ledger, follow, feasible) in [
        ("last payment missing", bank(650), None, false),
        ("first project stalled", late, Some(unit(1, 0)), false),
        ("paid before later loss", unrelated, None, true),
        ("income recovered", bank(1800), Some(unit(1, 0)), true),
    ] {
        let baseline = buy(ledger, &[root], &[]);
        let trial = buy(ledger, &[root], &[via(0, follow, 2000)]);
        assert_eq!(trial.actions, baseline.actions, "{reason}");
        assert_eq!(trial.net, baseline.net, "{reason}");
        assert_eq!(trial.delivery.is_some(), feasible, "{reason}");
    }
}

fn fast(lane: usize, cost: i32) -> Item {
    Item {
        cost,
        cycle: 1,
        duration: 54,
        ..unit(lane, 0)
    }
}

#[test]
fn a_completed_follow_up_cannot_bill_the_next_harvest() {
    let root = Item {
        required: true,
        income: 1200,
        stock: 200,
        ..fast(0, 53)
    };
    let paths = [via(0, Some(fast(1, 106)), 2000)];
    // At 64 the first product has earned 10. The last 2-credit payment
    // falls at 117, with only 63 earned. The next ledger sample is 192.
    for (cash, feasible) in [(53, false), (149, true)] {
        let p = buy(bank(cash), &[root], &paths);
        assert_eq!(p.delivery.is_some(), feasible, "cash={cash}");
    }
}

#[test]
fn a_future_start_cannot_release_a_current_reservation() {
    let ledger = Ledger {
        cash: [1053, 1053, 1053, 1053, 1553, 1553, 1553, 1553],
        reserve: 1000,
        ..bank(0)
    };
    let root = Item {
        required: true,
        ..fast(0, 53)
    };
    let reserved = Item {
        cost: 500,
        release: 500,
        ..unit(2, 0)
    };
    let route = via(0, Some(fast(4, 53)), 2000);
    fn propose(start: u32) -> Plan {
        Plan {
            actions: vec![
                Pick {
                    number: 0,
                    start: 0,
                },
                Pick { number: 1, start },
            ],
            ..Default::default()
        }
    }
    for (start, schedule) in [
        (0, (|_| Some(propose(0))) as Scheduler),
        (768, |_| Some(propose(768))),
    ] {
        let p = ledger
            .solve_with(schedule, &[root, reserved], &[route])
            .unwrap();
        assert_eq!(p.actions, propose(start).actions);
        assert_eq!(p.delivery.is_some(), start == 0, "start={start}");
    }
}
