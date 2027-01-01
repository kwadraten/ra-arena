use super::*;
use crate::{
    geography::Geography,
    options::Policy,
    rules::{Book, Quote},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

fn fixture() -> (Book, Value) {
    let mut book = Book::default();
    book.build_speed = 700;
    book.multi = 800;
    for (name, price) in [
        ("HTNK", 900),
        ("MTNK", 700),
        ("E1", 200),
        ("NAINDP", 2500),
        ("NAWEAP", 2000),
        ("GAPOWR", 800),
    ] {
        book.live.insert(
            name.into(),
            Quote {
                price: Some(price),
                frames: (name == "HTNK").then_some(735),
                ..Default::default()
            },
        );
    }
    let v = json!({"tick":0,"frame":0,"rally":[8,7],"units":[],"buildings":[
 {"id":"b1","type":"GACNST","x":1,"y":2},{"id":"b2","type":"GAWEAP","x":3,"y":2},
 {"id":"b3","type":"GAPILE","x":5,"y":2}],"actions":[
 {"id":"buy","kind":"produce","category":"vehicle","type":"HTNK"}],"production":[],
 "terrain":[],"enemies":[],"neutralBuildings":[],"economy":{"credits":10000,"powerOutput":200,"powerDrain":30}});
    (book, v)
}

fn at(book: &Book, v: &Value, f: impl FnOnce(&Turn)) {
    step(&mut Registry::default(), book, v, f);
}

fn step(registry: &mut Registry, book: &Book, v: &Value, f: impl FnOnce(&Turn)) {
    let w = World::read(v).unwrap();
    let ids = registry.advance(&w, book);
    let map = Geography::default();
    let policy = Policy::default();
    let intel = Intel::read(&w, book, policy);
    f(&Turn {
        w: &w,
        ids: &ids,
        map: &map,
        book,
        intel: &intel,
        policy,
    });
}

#[test]
fn packed_infantry_slots_do_not_count_as_new_recruits() {
    for (case, spawn) in [("separate", 6), ("overlap", 18)] {
        let (book, mut v) = fixture();
        let mut p = Production::default();
        let mut registry = Registry::default();
        v["actions"] = json!([{"id":"buy","kind":"produce","category":"infantry","type":"E1"}]);
        for frame in [0, 16, 32] {
            v["frame"] = json!(frame);
            v["tick"] = json!(frame / 16);
            let rifle = |i, x| {
                json!({
                    "id":format!("g{frame}_{i}"), "type":"E1", "category":"infantry", "health":100, "x":x,"y":3
                })
            };
            let x = 16 + frame / 16;
            v["units"] = json!([rifle(0, x), rifle(1, x)]);
            if frame == 16 {
                v["production"] =
                    json!([{"type":"E1","category":"infantry","state":"ready","progress":100}]);
            } else if frame == 32 {
                v["production"] = json!([]);
                v["units"].as_array_mut().unwrap().push(rifle(2, spawn));
            }
            step(&mut registry, &book, &v, |t| {
                p.observe(t);
                if frame == 0 {
                    p.submitted(t, &["buy".into()]);
                } else if frame == 32 {
                    assert_eq!(p.receipt("E1", 0), Some(true), "{case}");
                    if case == "separate" {
                        assert_eq!(p.deliveries, [t.ids.id(t.w.units[2])], "{case}");
                    } else {
                        assert!(p.deliveries.is_empty(), "{case}");
                    }
                }
            });
        }
    }
}

#[test]
fn projected_percent_and_last_free_stage() {
    for p in 0..=54 {
        assert_eq!(stage(p * 100 / 54), Some(p as u32), "step {p}");
    }
    for n in [-1, 2, 99, 101, i32::MAX] {
        assert_eq!(stage(n), None, "pct {n}");
    }
    for c in [0, 1, 52, 53, 54, 900, 100000] {
        let mut balance = c;
        for step in 0..=53 {
            assert_eq!(debt(c, step), balance, "quote {c}, step {step}");
            balance -= balance / (53 - step as i32).max(1);
        }
        assert_eq!(debt(c, 54), 0);
    }
    assert_eq!(due(900, 0, 13, 12, true), 0);
    assert_eq!(due(900, 0, 13, 13, true), 16);
    assert_eq!(due(900, 0, 13, 14, false), 33);
    assert_eq!(due(900, 53, 13, u32::MAX, false), 0);
}

#[test]
fn facility_type_count_power_and_live_base() {
    let (mut book, mut v) = fixture();
    let p = Production::default();
    for (output, expect) in [(100, 13), (99, 17), (70, 19), (0, 27)] {
        v["economy"]["powerOutput"] = json!(output);
        v["economy"]["powerDrain"] = json!(100);
        at(&book, &v, |t| {
            assert_eq!(p.period(t, "HTNK", "vehicle", 0), expect, "{output}")
        });
    }
    v["economy"]["powerOutput"] = json!(200);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"n","type":"NAYARD","x":7,"y":8}));
    at(&book, &v, |t| {
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 13);
        assert_eq!(p.period(t, "E1", "infantry", 0), 2);
        assert_eq!(p.period(t, "GAPOWR", "defense", 0), 9);
        assert_eq!(p.period(t, "HTNK", "aircraft", 0), 0);
    });
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"w","type":"NAWEAP","x":6,"y":8}));
    at(&book, &v, |t| {
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 10)
    });
    book.live.get_mut("HTNK").unwrap().frames = Some(540);
    at(&book, &v, |t| {
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 8)
    });
}

#[test]
fn budget_keeps_old_quote_on_discount_and_groups_tail() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    at(&book, &v, |t| {
        p.observe(t);
        p.submitted(t, &["buy".into()]);
    });
    v["frame"] = json!(16);
    v["production"] = json!([{"type":"HTNK","category":"vehicle","state":"building","progress":1,"queued":1},
 {"type":"MTNK","category":"vehicle","state":"queued","queued":2,"progress":0},
 {"type":"E1","category":"infantry","state":"building","progress":0}]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p","type":"NAINDP","x":7,"y":8}));
    v["economy"]["credits"] = json!(10);
    at(&book, &v, |t| {
        p.observe(t);
        let f = p.forecast(t, 1);
        assert_eq!(f.committed, 884 + 675 + 1050 + 200);
        assert_eq!((f.due, f.free, f.shortfall), (20, -10, 10));
        assert_eq!(p.reserve(t, "", "", 0), 0);
        assert_eq!(
            p.reserve(t, "HTNK", "vehicle", 13) - p.reserve(t, "", "", 13),
            12
        );
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 13);
        assert_eq!(p.reserve(t, "", "", 10000), f.committed);
    });
}

#[test]
fn lost_request_then_pause_resume_ready_delivery_and_assignment() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    for (frame, state, pct) in [
        (0, "", 0),
        (16, "", 0),
        (32, "", 0),
        (48, "building", 1),
        (64, "paused", 1),
        (80, "building", 3),
        (800, "ready", 100),
        (816, "", 0),
    ] {
        v["frame"] = json!(frame);
        v["production"] = if state.is_empty() {
            json!([])
        } else {
            json!([{"type":"HTNK","category":"vehicle","state":state,"progress":pct}])
        };
        if frame == 816 {
            v["units"] = json!([{"id":"new","type":"HTNK","x":5,"y":1}]);
        }
        at(&book, &v, |t| {
            p.observe(t);
            assert!(p.can_request("vehicle"), "frame {frame}");
            if matches!(frame, 0 | 32) {
                p.submitted(t, &["invalid".into(), "buy".into()]);
            }
            assert_eq!(
                p.forecast(t, 16).stalled,
                usize::from(frame == 64),
                "frame {frame}"
            );
            if frame < 816 {
                assert!(p.deliveries.is_empty());
            }
        });
    }
    assert_eq!(p.counts(), [2, 1, 1, 0, 1]);
    let actor = p.deliveries[0];
    p.assigned(&Default::default());
    assert_eq!(p.deliveries, [actor]);
    let sent = crate::execute::Dispatch::from([(actor, crate::execute::Issued::Guard)]);
    p.assigned(&sent);
    p.assigned(&sent);
    assert_eq!(p.counts(), [2, 1, 1, 1, 1]);
}

#[test]
fn queued_orders_can_overlap_and_depth_is_capped() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    v["production"] = json!([
        {"type":"HTNK","category":"vehicle","state":"building","progress":10,"queued":0}
    ]);
    at(&book, &v, |t| {
        p.observe(t);
        assert!(p.can_request("vehicle"));
        p.submitted(t, &["buy".into()]);
        assert!(p.submitted_at("HTNK", 0));
        // At most one order per category is accepted in the same frame.
        p.submitted(t, &["buy".into()]);
        assert_eq!(p.counts()[0], 1);
        assert!(p.can_request("vehicle"));
    });
    v["production"] = json!([
        {"type":"HTNK","category":"vehicle","state":"building","progress":20,"queued":0},
        {"type":"MTNK","category":"vehicle","state":"queued","queued":1,"progress":0}
    ]);
    v["frame"] = json!(16);
    at(&book, &v, |t| {
        p.observe(t);
        assert!(p.accepted_at("HTNK", 0));
        assert!(p.forecast(t, 13).committed > 0);
        // A queue row with head + queued item still leaves room for another order.
        assert!(p.can_request("vehicle"));
    });
    v["production"] = json!([
        {"type":"HTNK","category":"vehicle","state":"building","progress":20,"queued":2},
        {"type":"MTNK","category":"vehicle","state":"queued","queued":1,"progress":0}
    ]);
    v["frame"] = json!(32);
    at(&book, &v, |t| {
        p.observe(t);
        // Observed depth is four (head + two HTNK queued + one MTNK queued).
        assert!(!p.can_request("vehicle"));
    });
}

#[test]
fn an_inherited_head_does_not_settle_a_later_request() {
    for (old, tail) in [
        ("MTNK", false),
        ("MTNK", true),
        ("HTNK", false),
        ("HTNK", true),
    ] {
        let (book, mut v) = fixture();
        let mut p = Production::default();
        v["production"] = json!([{"type":old,"category":"vehicle","state":"ready","progress":100}]);
        at(&book, &v, |t| {
            p.observe(t);
            p.submitted(t, &["buy".into()]);
        });
        if tail {
            v["frame"] = json!(16);
            if old == "HTNK" {
                v["production"][0]["queued"] = json!(1);
            } else {
                v["production"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"type":"HTNK","category":"vehicle","state":"queued","queued":1}));
            }
            at(&book, &v, |t| p.observe(t));
            assert!(p.accepted_at("HTNK", 0), "{old} tail");
        }
        // The HTNK gain at handoff cannot be delivery of the new head.
        v["frame"] = json!(if tail { 32 } else { 16 });
        v["production"] =
            json!([{"type":"HTNK","category":"vehicle","state":"building","progress":0}]);
        v["units"] = json!([{"id":"prior","type":"HTNK","x":5,"y":1}]);
        at(&book, &v, |t| p.observe(t));
        assert!(p.accepted_at("HTNK", 0), "{old} tail={tail}");
        assert_eq!(p.receipt("HTNK", 0), None, "{old} tail={tail}");
        assert_eq!(p.counts(), [1, 1, 0, 0, 0], "{old} tail={tail}");

        v["frame"] = json!(768);
        v["production"] =
            json!([{"type":"HTNK","category":"vehicle","state":"ready","progress":100}]);
        at(&book, &v, |t| p.observe(t));
        v["frame"] = json!(784);
        v["production"] = json!([]);
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"new","type":"HTNK","x":6,"y":1}));
        at(&book, &v, |t| p.observe(t));
        assert_eq!(p.receipt("HTNK", 0), Some(true), "{old} tail={tail}");
    }
}

#[test]
fn a_preexisting_copy_cannot_confirm_or_expire_a_request_early() {
    for gone in [false, true] {
        let (book, mut v) = fixture();
        let mut p = Production::default();
        v["production"] =
            json!([{"type":"HTNK","category":"vehicle","state":"building","progress":1}]);
        at(&book, &v, |t| {
            p.observe(t);
            p.submitted(t, &["buy".into()]);
        });
        v["frame"] = json!(16);
        if gone {
            v["production"] = json!([]);
        } else {
            v["production"][0]["progress"] = json!(3);
        }
        at(&book, &v, |t| p.observe(t));
        assert!(p.submitted_at("HTNK", 0), "gone={gone}");
        assert!(!p.accepted_at("HTNK", 0), "gone={gone}");
        assert_eq!(p.receipt("HTNK", 0), None, "gone={gone}");
        v["frame"] = json!(32);
        at(&book, &v, |t| p.observe(t));
        assert_eq!(p.receipt("HTNK", 0), Some(false), "gone={gone}");
        assert_eq!(p.counts(), [1, 0, 0, 0, 1], "gone={gone}");
    }
}

#[test]
fn repeated_orders_settle_only_the_accepted_generation() {
    for (case, progress, gain, factory) in [
        ("delivery", 100, true, true),
        ("missing", 100, false, true),
        ("rollback", 1, true, true),
        ("capture", 100, false, false),
    ] {
        let (book, mut v) = fixture();
        let mut p = Production::default();
        for frame in [0, 16] {
            v["frame"] = json!(frame);
            if frame == 16 {
                v["production"] =
                    json!([{"type":"HTNK","category":"vehicle","state":"building","progress":1}]);
            }
            at(&book, &v, |t| {
                p.observe(t);
                p.submitted(t, &["buy".into()]);
            });
        }
        v["frame"] = json!(32);
        v["production"][0]["queued"] = json!(1);
        at(&book, &v, |t| p.observe(t));
        assert!(
            p.accepted_at("HTNK", 0) && p.accepted_at("HTNK", 16),
            "{case}"
        );
        v["frame"] = json!(768);
        if progress == 100 {
            v["production"][0]["state"] = json!("ready");
        }
        v["production"][0]["progress"] = json!(progress);
        at(&book, &v, |t| p.observe(t));
        v["frame"] = json!(784);
        if gain {
            v["units"] = json!([{"id":"new","type":"HTNK","x":6,"y":1}]);
        }
        if factory {
            v["production"] =
                json!([{"type":"HTNK","category":"vehicle","state":"building","progress":0}]);
        } else {
            v["production"] = json!([]);
            v["buildings"].as_array_mut().unwrap().remove(1);
        }
        at(&book, &v, |t| p.observe(t));
        assert_eq!(p.receipt("HTNK", 0), Some(case == "delivery"), "{case}");
        assert_eq!(p.receipt("HTNK", 16), (!factory).then_some(false), "{case}");
        assert_eq!(p.accepted_at("HTNK", 16), factory, "{case}");
    }
}

#[test]
fn queue_vanish_without_delivery_releases_slot_and_rewind_clears_state() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    at(&book, &v, |t| {
        p.observe(t);
        p.submitted(t, &["buy".into()]);
    });
    v["production"] = json!([{"type":"HTNK","category":"vehicle","state":"building","progress":1}]);
    for (frame, expected) in [(16, 0), (48, 1)] {
        v["frame"] = json!(frame);
        at(&book, &v, |t| {
            p.observe(t);
            assert_eq!(p.forecast(t, 64).stalled, expected);
        });
    }
    v["production"] = json!([]);
    v["frame"] = json!(64);
    at(&book, &v, |t| p.observe(t));
    assert_eq!(p.counts(), [1, 1, 0, 0, 1]);
    assert!(p.can_request("vehicle"));
    v["frame"] = json!(0);
    at(&book, &v, |t| p.observe(t));
    assert_eq!(p.counts(), [0; 5]);
}

#[test]
fn conservative_receipts_require_history_and_reset_on_gap() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    for n in 0..=16 {
        v["frame"] = json!(16 * n);
        v["economy"]["credits"] = json!(1000 + n * 20);
        at(&book, &v, |t| {
            p.observe(t);
            let expected = if n == 16 { 160 } else { 0 };
            assert_eq!(p.receipt_estimate(256), expected, "sample {n}");
            assert_eq!(p.forecast(t, 256).income, expected, "sample {n}");
        });
    }
    v["frame"] = json!(512);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.receipt_estimate(256), 0);
        assert_eq!(p.forecast(t, 256).income, 0);
    });
}

#[test]
fn income_only_matches_the_forecast_even_with_a_pending_bill() {
    let (book, v) = fixture();
    at(&book, &v, |t| {
        let mut p = Production::default();
        p.observe(t);
        // 320 received in 256 frames, discounted by half: 5/8 per frame.
        p.receipts.extend([(128, 128), (128, 192)]);
        for pending in [false, true] {
            if pending {
                p.submitted(t, &["buy".to_owned()]);
            }
            for (frames, want) in [(0, 0), (1, 0), (3, 1), (384, 240), (1200, 750)] {
                let full = p.forecast(t, frames);
                assert_eq!(full.committed, if pending { 900 } else { 0 });
                assert_eq!(full.income, want, "frames={frames} pending={pending}");
                assert_eq!(
                    p.receipt_estimate(frames),
                    want,
                    "frames={frames} pending={pending}"
                );
            }
        }
    });
}

#[test]
fn expansion_cash_delays_returns_without_delaying_bills_or_counting_repairs_twice() {
    let (book, mut v) = fixture();
    v["production"] = json!([{"type":"HTNK","category":"vehicle","state":"building","progress":1}]);
    v["economy"]["credits"] = json!(700);
    at(&book, &v, |t| {
        let mut p = Production::default();
        p.observe(t);
        let flat = p.schedule_bank(t, 100, false);
        assert_eq!(flat, p.schedule_bank(t, 100, true));
        assert!(flat[7] < 0);
        p.receipts = VecDeque::from([(128, 256), (128, 256)]);
        let normal = p.schedule_bank(t, 100, false);
        let stressed = p.schedule_bank(t, 100, true);
        for (i, due) in buro_strategy::production::DATES.into_iter().enumerate() {
            assert_eq!(normal[i] - flat[i], due as i32);
            assert_eq!(stressed[i] - flat[i], due.saturating_sub(384) as i32 / 2);
        }
        assert_eq!(normal, p.schedule_bank(t, 100, false));
    });
}

#[test]
fn expansion_requires_demand_time_and_money() {
    let (book, mut v) = fixture();
    let p = Production::default();
    v["economy"]["credits"] = json!(50000);
    at(&book, &v, |t| {
        assert_eq!(p.investment(t, "NAWEAP", "HTNK", "vehicle", 500), -2000);
        assert!(p.investment(t, "NAWEAP", "HTNK", "vehicle", 20000) > 0);
        assert!(p.investment(t, "NAINDP", "HTNK", "vehicle", 20000) > 0);
        assert_eq!(
            p.investment(t, "NAWEAP", "UNKNOWN", "vehicle", 10000),
            i32::MIN
        );
    });
    v["economy"]["credits"] = json!(500);
    at(&book, &v, |t| {
        assert!(p.investment(t, "NAWEAP", "HTNK", "vehicle", 20000) < 0)
    });
}

#[test]
fn pending_reserves_until_timeout_and_unrelated_gain_does_not_confirm() {
    let (book, mut v) = fixture();
    let mut p = Production::default();
    at(&book, &v, |t| {
        p.observe(t);
        p.submitted(t, &["buy".into()]);
        let f = p.forecast(t, 13);
        assert_eq!((f.committed, f.due), (900, 16));
    });
    v["production"] =
        json!([{"type":"HTNK","category":"vehicle","state":"building","progress":50}]);
    v["frame"] = json!(16);
    at(&book, &v, |t| p.observe(t));
    v["frame"] = json!(32);
    v["production"] = json!([]);
    v["units"] = json!([{"id":"gift","type":"HTNK","x":5,"y":1}]);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.counts(), [1, 1, 0, 0, 1]);
        assert_eq!(p.forecast(t, 13).committed, 0);
    });
}

#[test]
#[ignore = "requires explicit BURO_RULES and BURO_RUNS paths"]
fn stock_forecasts() {
    use crate::rules::Sources;
    use std::{env, fs, path::PathBuf};
    let external =
        |name| PathBuf::from(env::var_os(name).expect("set BURO_RULES and BURO_RUNS paths"));
    let book = Book::load(
        &Sources {
            base: Some(external("BURO_RULES")),
            ..Sources::default()
        },
        None,
    )
    .unwrap();
    let (_, mut v) = fixture();
    let p = Production::default();
    for (out, expected) in [
        (100, [12, 13, 2]),
        (99, [15, 17, 2]),
        (70, [17, 19, 3]),
        (0, [24, 27, 4]),
    ] {
        v["economy"]["powerOutput"] = json!(out);
        v["economy"]["powerDrain"] = json!(100);
        at(&book, &v, |t| {
            let periods = [
                p.period(t, "MTNK", "vehicle", 0),
                p.period(t, "HTNK", "vehicle", 0),
                p.period(t, "E1", "infantry", 0),
            ];
            assert_eq!(periods, expected, "power={out}");
        });
    }
    let mut samples = 0;
    let mut windows = 0;
    let mut exact = 0;
    let mut over = 0;
    for path in fs::read_dir(external("BURO_RUNS")).unwrap() {
        let path = path.unwrap().path().join("buro.tsv");
        if !path.is_file() {
            continue;
        }
        assert!(fs::metadata(&path).unwrap().len() <= 8 * 1024 * 1024);
        let data = fs::read_to_string(&path).unwrap();
        let rows: Vec<_> = data
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .collect();
        let Some(start) = rows.iter().position(|r| r[4].starts_with("produce-")) else {
            continue;
        };
        let code = rows[start][4]
            .split_whitespace()
            .next()
            .unwrap()
            .strip_prefix("produce-")
            .unwrap();
        assert!(matches!(code, "NAPOWR" | "GAPOWR" | "YAPOWR"));
        let capital = rows[start][1].parse::<i32>().unwrap();
        let (_, mut frame) = fixture();
        frame["buildings"] = json!([{"id":"yard","type":rows[start][2],"x":1,"y":2}]);
        frame["actions"] =
            json!([{"id":"plant","type":code,"category":"building","kind":"produce"}]);
        let mut state = Production::default();
        for (idx, r) in rows.iter().enumerate().skip(start) {
            let cash = r[1].parse::<i32>().unwrap();
            frame["frame"] = json!(r[0].parse::<u32>().unwrap());
            frame["economy"]["credits"] = json!(cash);
            if idx != start {
                let Some((name, pct)) = r[8].rsplit_once('-') else {
                    break;
                };
                if code != name {
                    break;
                }
                frame["production"] = json!([{"type":code,"category":"building","state":"building","progress":pct.parse::<i32>().unwrap()}]);
            }
            at(&book, &frame, |t| {
                state.observe(t);
                if idx == start {
                    state.submitted(t, &["plant".into()]);
                }
                let f = state.forecast(t, 16);
                let cost = book.get(code, "building", 0, None).price;
                assert_eq!(cash - f.committed, capital - cost, "row {idx} in {path:?}");
                samples += usize::from(idx != start);
                for h in [1, 4, 12, 24] {
                    let Some(next) = rows.get(idx + h) else {
                        continue;
                    };
                    if !next[8].starts_with(code) {
                        continue;
                    }
                    let actual = cash - next[1].parse::<i32>().unwrap();
                    let upper = state.forecast(t, (16 * h) as u32).due;
                    assert!(
                        upper >= actual,
                        "{idx} h={h} predicted {upper} paid {actual} {path:?}"
                    );
                    windows += 1;
                    exact += usize::from(upper == actual);
                    over = over.max(upper - actual);
                }
            });
        }
    }
    assert!(samples > 0 && windows > 0);
    eprintln!("observations {samples} windows {windows} exact {exact} max_excess {over}");
}

#[test]
fn visible_power_capacity_can_restore_fast_billing() {
    let (mut book, mut v) = fixture();
    let mut p = Production::default();
    book.live.get_mut("GAPOWR").unwrap().power = Some(200);
    v["economy"]["powerOutput"] = json!(0);
    v["economy"]["powerDrain"] = json!(100);
    v["production"] = json!([{"type":"HTNK","category":"vehicle","state":"building","progress":0}]);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 27);
        assert_eq!(p.forecast(t, 26).due, 16);
    });
    v["frame"] = json!(16);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"power","type":"GAPOWR","x":9,"y":3}));
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 27);
        assert_eq!(p.forecast(t, 26).due, 33);
        assert_eq!(p.reserve(t, "HTNK", "vehicle", 26), 66);
    });
    v["frame"] = json!(32);
    v["economy"]["powerOutput"] = json!(200);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 13);
    });
}

#[test]
fn unfinished_power_can_change_another_lane_before_horizon() {
    let (mut book, mut v) = fixture();
    let mut p = Production::default();
    book.live.get_mut("GAPOWR").unwrap().power = Some(200);
    v["economy"]["powerOutput"] = json!(0);
    v["economy"]["powerDrain"] = json!(100);
    v["production"] = json!([{"type":"HTNK","category":"vehicle","state":"building","progress":0},
 {"type":"GAPOWR","category":"building","state":"ready","progress":100}]);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.period(t, "HTNK", "vehicle", 0), 27);
        assert_eq!(p.forecast(t, 384).due, 16 + 29 * 17);
    });
    v["frame"] = json!(16);
    v["production"][1]["state"] = json!("paused");
    v["production"][1]["progress"] = json!(0);
    at(&book, &v, |t| {
        p.observe(t);
        assert_eq!(p.forecast(t, 384).due, 16 + 14 * 17 + 22 * 15);
    });
}

#[test]
fn repair_window_uses_global_phase_and_kind() {
    let b = crate::rules::tests::compile(
        "[General]\nRepairStep=8\nRepairPercent=15%\nRepairRate=.016\n[PLANT]\nCost=800\nStrength=750",
    );
    let plant = b.get("PLANT", "building", 0, None);
    assert_eq!(repair_window(&b, plant, 0, 1), (8, 1));
    assert_eq!(repair_window(&b, plant, 1, 13), (0, 0));
    assert_eq!(repair_window(&b, plant, 1, 14), (8, 1));
    assert_eq!(repair_window(&b, plant, 11104, 16), (8, 1));
    assert_eq!(repair_window(&b, plant, 11088, 32), (24, 3));
    let mut no = plant;
    no.click_repair = false;
    assert_eq!(repair_window(&b, no, 0, 100), (0, 0));
}

#[test]
fn a_long_time_without_loads_ends_the_harvest() {
    let mut p = Production::default();
    assert!(!p.dry(3 * SEASON - 1), "everybody is poor in the opening");
    assert!(p.dry(3 * SEASON), "not one load in a season");
    p.earned.push_back((3 * SEASON, TRICKLE - 1));
    assert!(p.dry(3 * SEASON + 1), "a trickle buys nothing");
    p.earned.push_back((3 * SEASON + 1, 1));
    assert!(!p.dry(3 * SEASON + 2), "the miners are at work again");
}

#[test]
fn a_second_sale_waits_for_the_first() {
    let mut p = Production::default();
    assert!(p.settled(16));
    p.irregular_until = 192;
    assert!(!p.settled(16), "the first building is still listed");
    assert!(!p.settled(192));
    assert!(p.settled(193));
}

#[test]
fn only_a_replacement_accepted_after_a_submitted_cancel_gets_one_cycle() {
    let (mut book, mut v) = fixture();
    book.live.insert(
        "GAPILL".into(),
        Quote {
            price: Some(500),
            frames: Some(270),
            ..Default::default()
        },
    );
    let mut observe = |p: &mut Production, frame: u32, head: &str, order: &str| {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        v["production"] = if head.is_empty() {
            json!([])
        } else {
            json!([{"type":head,"category":"defense","state":"building","progress":3}])
        };
        v["actions"] = if head.is_empty() {
            json!([{"id":"buy","kind":"produce","category":"defense","type":"GAPILL"}])
        } else {
            json!([{"id":"stop","kind":"cancel","category":"defense","type":head}])
        };
        at(&book, &v, |t| {
            p.observe(t);
            if !order.is_empty() {
                p.submitted(t, &[order.to_owned()]);
            }
        });
        p.reordered_defense("GAPILL")
    };
    for (cancel, buy, applies) in [
        ("stop", "buy", true),
        ("", "buy", false),
        ("stop", "", false),
    ] {
        let mut p = Production::default();
        assert!(!observe(&mut p, 0, "GTGCAN", cancel));
        assert!(!observe(&mut p, 16, "", buy));
        assert_eq!(observe(&mut p, 32, "GAPILL", ""), applies);
        assert_eq!(observe(&mut p, 112, "GAPILL", ""), applies);
        assert!(!p.reordered_defense("GTGCAN"));
        assert!(
            !observe(&mut p, 512, "GAPILL", ""),
            "a stalled line can be cleared again"
        );
    }
    let mut p = Production::default();
    assert!(!observe(&mut p, 0, "", "buy"));
    assert!(!observe(&mut p, 16, "GAPILL", "stop"));
    assert!(
        !observe(&mut p, 32, "GAPILL", ""),
        "the cancel did not take"
    );
    assert!(!observe(&mut p, 48, "", "buy"));
    assert!(!observe(&mut p, 64, "", ""));
    assert!(!observe(&mut p, 80, "", ""), "the replacement was rejected");
    assert!(!observe(&mut p, 96, "GAPILL", ""), "unattributed head");
    assert!(!observe(&mut p, 32, "", "buy"));
    assert!(!observe(&mut p, 48, "GAPILL", ""), "clock reset");
    assert!(!observe(&mut p, 64, "GAPILL", "stop"));
    assert!(!observe(&mut p, 80, "", "buy"));
    assert!(
        observe(&mut p, 96, "GAPILL", ""),
        "fresh copy of the same type"
    );
}
