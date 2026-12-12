use super::{abi::*, model::BotView, seat::Seat};
use vera20k_wasm_ext::{self as upstream, Area, Order, Query, SimHost, Status};

fn view() -> BotView {
    serde_json::from_str(include_str!("../../../../tests/protocol/moon-opening.json")).unwrap()
}

#[test]
fn generated_ids_match_compiled_abi() {
    let table: serde_json::Value =
        serde_json::from_str(include_str!("../../../../protocol/generated/wasm-abi.json")).unwrap();
    assert_eq!(table["module"], upstream::SIM_IMPORT_MODULE);
    assert_eq!(
        table["properties"].as_object().unwrap().len(),
        upstream::PROPERTIES.len()
    );
    for (id, &name) in upstream::PROPERTIES.iter().enumerate() {
        assert_eq!(table["properties"][name], id, "{name}");
    }
    assert_eq!(
        table["imports"].as_object().unwrap().len(),
        upstream::IMPORTS.len()
    );
    for &(name, signature) in upstream::IMPORTS {
        assert_eq!(table["imports"][name], signature, "{name}");
    }
    assert_eq!(table["sizes"]["query"], Query::HEADER);
    assert_eq!(table["sizes"]["clause"], Query::CLAUSE);
    assert_eq!(table["sizes"]["order"], Order::HEADER);
    assert_eq!(MAX_CLAUSES, Query::MAX_CLAUSES as u64);
    assert_eq!(MEMORY_BYTES, upstream::Limits::BOT.memory_bytes as u64);
    assert_eq!(MAX_SCAN, upstream::MAX_SCAN);
    assert_eq!(MAX_UNITS, Order::MAX_UNITS as u64);
}

fn query() -> Query {
    Query {
        scope: SCOPE_OBJECTS,
        area: Area::Map,
        type_ref: 0,
        owner: 0,
        viewpoint: REF_HOUSE,
        after: 0,
        clauses: vec![],
        max_scan: MAX_SCAN,
    }
}

#[test]
fn inspection_reports_ignored_exports_without_executing_them() {
    let bytes = wat::parse_str(r#"(module
        (memory (export "memory") 1)
        (func (export "on_frame") unreachable)
        (func (export "extra") unreachable))"#).unwrap();
    let report = super::inspection(&bytes).unwrap();
    assert_eq!(report["callbacks"], serde_json::json!(["on_frame"]));
    assert_eq!(report["ignoredFunctionExports"], serde_json::json!(["extra"]));
}

#[test]
fn unsupported_filters_are_not_empty_searches() {
    let mut seat = Seat::default();
    seat.observe(view()).unwrap();
    let mut q = query();
    let clause = |p| upstream::Clause {
        subject: upstream::ClauseSubject::Property(p),
        op: upstream::Op::Eq,
        value: 1,
    };
    for property in [PROP_PLACEABLE, PROP_MONEY, PROP_LAND_TYPE] {
        q.clauses = vec![clause(property)];
        let (page, status) = seat.find(&q, 32).unwrap();
        assert_eq!((page.scanned, status), (0, Status::Unsupported));
    }
    q.clauses = vec![clause(PROP_ON_MAP)];
    assert_eq!(seat.find(&q, 32).unwrap().0.found, [(1, 1)]);
    assert_eq!(seat.get(REF_CELL, PROP_PLACEABLE).unwrap().1, Status::Unsupported);
    let take = Order { kind: CMD_TAKE_PRODUCT, target: 0, value: i64::from(FACTORY_INFANTRY), units: vec![] };
    assert_eq!(seat.order(REF_HOUSE, &take).unwrap(), Status::Unsupported);
    assert!(!seat.refused && seat.pending.is_empty());
}

#[test]
fn health_reads_and_filters_only_use_the_projected_bar() {
    let mut seat = Seat::default();
    let mut v = view();
    v.units[0].health = Some(60);
    let mut contact = v.units[0].clone();
    contact.id = "enemy".into();
    contact.health = Some(55);
    v.enemies.push(contact);
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.get(1, PROP_HEALTH_PERCENT).unwrap(), (60, Status::Ok));
    assert_eq!(seat.get(2, PROP_HEALTH_PERCENT).unwrap(), (55, Status::Ok));
    for name in ["Health", "Strength"] {
        let id = upstream::PROPERTIES.iter().position(|&p| p == name).unwrap() as i32;
        assert_eq!(seat.get(2, id).unwrap(), (0, Status::Unsupported));
    }
    let mut q = query();
    q.clauses.push(upstream::Clause {
        subject: upstream::ClauseSubject::Property(PROP_HEALTH_PERCENT),
        op: upstream::Op::Eq,
        value: 55,
    });
    assert_eq!(seat.find(&q, 32).unwrap().0.found, [(2, 2)]);
    for bar in [None, Some(-5), Some(59), Some(105)] {
        v.enemies[0].health = bar;
        seat.observe(v.clone()).unwrap();
        assert_eq!(seat.get(2, PROP_HEALTH_PERCENT).unwrap(), (0, Status::Unsupported));
        assert!(seat.find(&q, 32).unwrap().0.found.is_empty());
    }
    v.enemies[0].health = Some(0);
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.get(2, PROP_HEALTH_PERCENT).unwrap(), (0, Status::Ok));
    v.enemies.clear();
    seat.observe(v).unwrap();
    assert_eq!(seat.get(2, PROP_HEALTH_PERCENT).unwrap(), (0, Status::Gone));
}

#[test]
fn visibility_and_ownership_invalidate_handles() {
    let mut seat = Seat::default();
    let mut visible = view();
    let mut contact = visible.units[0].clone();
    contact.id = "contact".into();
    visible.enemies.push(contact);
    seat.observe(visible.clone()).unwrap();
    let mut q = query();
    q.max_scan = 1;
    let (page, status) = seat.find(&q, 32).unwrap();
    assert_eq!(status, Status::Ok);
    assert_eq!((page.scanned, page.skipped, page.resume), (1, 0, Some(2)));
    q.after = page.resume.unwrap();
    assert_eq!(seat.find(&q, 32).unwrap().0.found, [(2, 2)]);
    q.viewpoint += 1;
    assert_eq!(seat.find(&q, 32).unwrap().1, Status::Refused);
    seat.observe(view()).unwrap();
    assert_eq!(seat.get(2, PROP_CELL).unwrap(), (0, Status::Gone));
    assert_eq!(seat.get(1, PROP_OWNER).unwrap(), (REF_HOUSE, Status::Ok));
    seat.observe(visible.clone()).unwrap();
    assert_eq!(seat.find(&query(), 32).unwrap().0.found, [(1, 1), (3, 3)]);
    visible.enemies[0].owner = Some("another".into());
    seat.observe(visible).unwrap();
    assert_eq!(seat.get(3, PROP_TYPE).unwrap(), (0, Status::Gone));
}

#[test]
fn atomic_rejection_and_expanded_count() {
    let mut seat = Seat::default();
    let mut v = view();
    v.max_orders_per_step = super::model::DEFAULT_BOT_VIEW_MAX_ORDERS_PER_STEP;
    let mut order = Order {
        kind: CMD_DEPLOY_MCV,
        target: 0,
        value: 0,
        units: vec![1],
    };
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["a0_0"]);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty() && seat.refused);
    seat.observe(v).unwrap();
    order.units.push(2);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty() && seat.refused);
}

#[test]
fn batch_channels_reject_conflicts_even_with_distinct_action_ids() {
    let mut seat = Seat::default();
    let mut v = view();
    v.max_orders_per_step = 4;
    v.units[0].capabilities = Some(vec!["stop".into()]);
    let mut order = Order { kind: CMD_DEPLOY_MCV, target: 0, value: 0, units: vec![1] };
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    order.kind = CMD_STOP;
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.refused && seat.pending.is_empty());
    seat.observe(v.clone()).unwrap();
    order.units.push(1);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.refused && seat.pending.is_empty());

    v.actions = serde_json::from_value(serde_json::json!([
        {"id":"a","kind":"produce","type":"PWR","category":"building"},
        {"id":"b","kind":"produce","type":"DOG","category":"infantry"},
        {"id":"c","kind":"place","type":"PWR","category":"building","x":3,"y":4}
    ])).unwrap();
    seat.observe(v.clone()).unwrap();
    let power = REF_TYPE | seat.lookup(NAME_TECHNO_TYPE, "PWR").unwrap().0 as i64;
    let dog = REF_TYPE | seat.lookup(NAME_TECHNO_TYPE, "DOG").unwrap().0 as i64;
    order.units.clear();
    order.kind = CMD_QUEUE_PRODUCTION;
    order.value = power;
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    order.value = dog;
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["a", "b"]);
    order.kind = CMD_PLACE_READY_BUILDING;
    order.target = REF_CELL | (3 << 16) | 4;
    order.value = power;
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.refused && seat.pending.is_empty());
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    seat.observe(v).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["c"]);
}

#[test]
fn reject_start_imports_and_oversize_before_compilation() {
    for (section, reason) in [
        (&b"\x08\x01\x00"[..], "start section"),
        (&b"\x02\x07\x01\x01x\x01y\x00\x00"[..], "unsupported import"),
        (&b"\x05\x04\x01\x00\x81\x04"[..], "invalid bot memory"),
    ] {
        let data = [b"\0asm\x01\0\0\0".as_slice(), section].concat();
        assert!(
            super::load(&data)
                .err()
                .unwrap()
                .to_string()
                .contains(reason)
        );
    }
    assert!(super::load(&vec![0; FILE_BYTES as usize + 1]).is_err());
}

#[test]
fn imports_must_use_the_reviewed_module_and_function_type() {
    let module = |name: &str, function: &str, signature: &str| {
        wat::parse_str(format!(
            r#"(module
                (import "{name}" "{function}" (func {signature}))
                (memory (export "memory") 1)
                (func (export "on_frame")))"#
        )).unwrap()
    };
    super::load(&module("vera:sim@1.0", "frame", "(result i32)")).unwrap();
    for (name, function, signature) in [
        ("vera:sim@2.0", "frame", "(result i32)"),
        ("wasi_snapshot_preview1", "clock_time_get", "(result i32)"),
        ("vera:sim@1.0", "frame", "(result i64)"),
        ("vera:sim@1.0", "get", "(param i32 i32 i32) (result i32)"),
        ("vera:sim@1.0", "set", "(param i64 i32 i64) (result i32)"),
    ] {
        assert!(super::load(&module(name, function, signature)).is_err(), "{name}::{function}");
    }
}

#[test]
fn public_rules_are_seat_local_and_survive_quiet_frames() {
    let mut seat = Seat::default();
    let options = serde_json::json!({"startingCredits":10000,"unitCount":0,"bases":true,"techLevel":10,
        "shortGame":true,"superWeapons":false,"mcvRedeploy":false,"allyChangeAllowed":false,
        "buildOffAlly":true,"shroud":true,"fogOfWar":false});
    let snapshot = |revision: i32, base: Option<i32>, code: &str| {
        let mut v = view();
        v.frame = 16 * (revision - 1);
        v.match_info = Some(serde_json::from_value(serde_json::json!({
            "revision":revision,"baseRevision":base,"effectiveFrame":v.frame,
            "map":{"width":64,"height":64,"coordinates":"rx-ry","theater":"SNOW"},
            "mode":{"domain":"yr","id":"duel","modeClass":"ManBattle","originalRow":6},
            "competitorSeats":2,"role":"competitor","initialOptions":options,"currentOptions":options,
            "rulesState":"partial","typeRules":[{"code":code,"price":500,"power":-10,"access":"allowed"}],
            "objectiveState":"none","objectives":[]
        })).unwrap());
        v
    };
    seat.observe(snapshot(1, None, "PWR")).unwrap();
    let (id, status) = seat.lookup(NAME_TECHNO_TYPE, "PWR").unwrap();
    assert_eq!(status, Status::Ok);
    let key = "ra-arena/match-info-v1/allowed/PWR";
    let (string_id, found) = seat.lookup(NAME_STRING, key).unwrap();
    assert_eq!(found, Status::Ok);
    assert_eq!(seat.name_of(NAME_STRING, string_id).unwrap().0, key);
    let pwr = REF_TYPE | id as i64;
    seat.observe(view()).unwrap();
    assert_eq!(seat.get(pwr, PROP_COST).unwrap(), (500, Status::Ok));
    assert_eq!(seat.get(pwr, PROP_POWER).unwrap(), (-10, Status::Ok));
    assert_eq!(
        seat.lookup(NAME_STRING, "ManBattle").unwrap(),
        (1, Status::Ok)
    );
    assert_eq!(
        seat.lookup(NAME_STRING, "ra-arena/match-info-v1/yr/navalwar")
            .unwrap()
            .1,
        Status::NotFound
    );
    assert!(seat.observe(snapshot(3, Some(1), "FACT")).is_err());
    // Rejected deltas and resets must leave the old revision and handles usable.
    for base in [None, Some(1)] {
        let mut bad = snapshot(2, base, "FACT");
        let rows = &mut bad.match_info.as_mut().unwrap().type_rules;
        rows.push(rows[0].clone());
        assert!(seat.observe(bad).is_err());
        assert_eq!(seat.lookup(NAME_TECHNO_TYPE, "FACT").unwrap().1, Status::NotFound);
        assert_eq!(seat.get(pwr, PROP_COST).unwrap(), (500, Status::Ok));
        assert_eq!(seat.lookup(NAME_STRING, key).unwrap(), (string_id, Status::Ok));
    }
    assert!(seat.observe(snapshot(2, Some(1), "")).is_err());
    assert!(seat.observe(snapshot(2, Some(1), "PWR")).is_err());
    seat.observe(snapshot(2, Some(1), "FACT")).unwrap();
    assert_eq!(seat.get(pwr, PROP_COST).unwrap().1, Status::Ok);
    assert_eq!(seat.lookup(NAME_STRING, key).unwrap(), (string_id, Status::Ok));
    seat.observe(snapshot(5, None, "FACT")).unwrap();
    assert_eq!(seat.lookup(NAME_STRING, key).unwrap().1, Status::NotFound);
    assert_eq!(seat.get(pwr, PROP_COST).unwrap().1, Status::Unsupported);
    assert_eq!(seat.lookup(NAME_TECHNO_TYPE, "PWR").unwrap().1, Status::NotFound);
    assert_ne!(seat.lookup(NAME_TECHNO_TYPE, "FACT").unwrap().0, id);
    let mut other = Seat::default();
    other.observe(view()).unwrap();
    assert_eq!(
        other.lookup(NAME_TECHNO_TYPE, "PWR").unwrap().1,
        Status::NotFound
    );
}

#[test]
fn explored_cells_skip_unknowns_before_paging_and_charging() {
    let mut seat = Seat::default();
    let mut v = view();
    let cell = |x: i64| REF_CELL | (x << 16) | 3i64;
    let mut q = query();
    q.scope = SCOPE_CELLS;
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.get(cell(7i64), PROP_LAND_TYPE).unwrap().1, Status::Unsupported);
    assert_eq!(seat.find(&q, 8).unwrap().1, Status::Unsupported);
    for row in ["iffr", "2ffb"] {
        v.explored_terrain = Some(vec![super::model::ExploredRow {x:7,y:3,cells:row.into()}]);
        seat.observe(v.clone()).unwrap();
        assert_eq!(seat.get(cell(7), PROP_LAND_TYPE).unwrap(), (2, Status::Ok));
        assert_eq!(seat.get(cell(8), PROP_LAND_TYPE).unwrap(), (0, Status::NotFound));
        assert_eq!(seat.get(cell(8), PROP_REVEALED).unwrap(), (0, Status::Ok));
        assert_eq!(seat.get(cell(10), PROP_LAND_TYPE).unwrap(), (11, Status::Ok));
        q.max_scan = 1;
        q.after = 0;
        let first = seat.find(&q, 8).unwrap().0;
        assert_eq!(first, seat.find(&q, 8).unwrap().0);
        assert_eq!((first.scanned,first.skipped,first.found[0].1),(1,0,cell(7)));
        q.after = first.resume.unwrap();
        let second = seat.find(&q, 8).unwrap().0;
        assert_eq!((second.scanned,second.skipped,second.found[0].1),(1,0,cell(10)));
        assert_eq!(second.resume,None);
    }
    v.explored_terrain = Some(vec![]);
    seat.observe(v).unwrap();
    assert_eq!(seat.get(cell(7), PROP_LAND_TYPE).unwrap().1, Status::NotFound);
    assert_eq!(seat.find(&q, 8).unwrap().0.scanned, 0);
}

#[test]
fn strategic_clicks_require_capabilities_and_prefer_candidates() {
    for (command, direct, strategic) in [
        (CMD_ATTACK_MOVE, "attack_move", "attack_march"),
        (CMD_MOVE, "move", "march"),
    ] {
        let mut seat = Seat::default();
        let mut v = view();
        let order = Order {
            kind: command,
            target: REF_CELL | (93 << 16) | 106,
            value: 0,
            units: vec![1],
        };
        v.units[0].capabilities = Some(vec![direct.into()]);
        seat.observe(v.clone()).unwrap();
        assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
        assert_eq!(seat.pending, [format!("r:0:{direct}:u1:93:106")]);
        v.units[0]
            .capabilities
            .as_mut()
            .unwrap()
            .push(strategic.into());
        // Without a map or a live sample, only the direct request is authorized.
        seat.observe(v.clone()).unwrap();
        assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
        assert_eq!(seat.pending, [format!("r:0:{direct}:u1:93:106")]);
        v.explored_terrain = Some(vec![]);
        seat.observe(v.clone()).unwrap();
        assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
        assert_eq!(seat.pending, [format!("r:0:{strategic}:u1:93:106")]);
        v.actions[1].kind = direct.into();
        v.actions[1].x = Some(93);
        v.actions[1].y = Some(106);
        seat.observe(v).unwrap();
        assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
        assert_eq!(seat.pending, ["a0_0"]);
    }
}

// The host tests separately prove that hidden changes cannot alter the projected
// snapshot. Here even the opaque source aliases differ between projections.
#[test]
fn guest_reads_metering_and_receipts_follow_only_visible_history() {
    let bytes = wat::parse_str(format!(r#"(module
        (import "vera:sim@1.0" "find" (func $find (param i32 i32 i32 i32 i32) (result i32)))
        (import "vera:sim@1.0" "get" (func $get (param i64 i32 i32) (result i32)))
        (import "vera:sim@1.0" "get_many" (func $batch (param i32 i32 i32 i32 i32 i32) (result i32)))
        (import "vera:sim@1.0" "order" (func $order (param i64 i32 i32) (result i32)))
        (import "vera:sim@1.0" "random" (func $rng (param i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (func (export "on_frame")
          (i64.store (i32.const 40) (i64.const {REF_HOUSE}))
          (i64.store (i32.const 48) (i64.const 0))
          (i32.store (i32.const 64) (call $find (i32.const 0) (i32.const 64) (i32.const 80) (i32.const 1) (i32.const 96)))
          (i64.store (i32.const 48) (i64.load (i32.const 104)))
          (i64.store (i32.const 88) (i64.const 0))
          (i32.store (i32.const 68) (call $find (i32.const 0) (i32.const 64) (i32.const 88) (i32.const 1) (i32.const 112)))
          (i32.store (i32.const 128) (i32.const {PROP_CELL}))
          (i32.store (i32.const 132) (call $batch (i32.const 80) (i32.const 2) (i32.const 128) (i32.const 1) (i32.const 144) (i32.const 136)))
          (i32.store (i32.const 160) (call $get (i64.const 2) (i32.const {PROP_CELL}) (i32.const 168)))
          (i32.store (i32.const 176) (call $get (i64.const 2) (i32.const {PROP_CELL}) (i32.const 184)))
          (i32.store (i32.const 192) (i32.const {CMD_DEPLOY_MCV}))
          (i32.store (i32.const 196) (i32.const 1))
          (i64.store (i32.const 216) (i64.const 1))
          (i32.store (i32.const 224) (call $order (i64.const {REF_HOUSE}) (i32.const 192) (i32.const 32)))
          (drop (call $rng (i32.const 0) (i32.const 1000) (i32.const 228)))))"#)).unwrap();

    let run = |alias: &str| {
        let mut guest = super::load(&bytes).unwrap();
        let mut seat = Seat::default();
        let mut history = Vec::new();
        for (step, expected) in [2, 2, 0, 3, 4, 0].into_iter().enumerate() {
            let mut v = view();
            v.frame = step as i32 * 16;
            if expected != 0 {
                let mut unit = v.units[0].clone();
                unit.id = alias.to_owned();
                unit.owner = Some(if step == 4 { "third" } else { "rival" }.into());
                unit.x += 2;
                v.enemies.push(unit);
            }
            if step == 5 {
                v.actions.clear();
            }
            seat.observe(v).unwrap();
            let used = guest
                .call(super::Export::Frame, 500_000, &mut seat)
                .unwrap();
            let m = guest.memory();
            let word = |i: usize| i32::from_le_bytes(m[i..i + 4].try_into().unwrap());
            let wide = |i: usize| i64::from_le_bytes(m[i..i + 8].try_into().unwrap());
            assert_eq!((word(64), word(68)), (Status::Ok as i32, Status::Ok as i32));
            assert_eq!((wide(80), wide(104), wide(88)), (1, 2, expected));
            assert_eq!(wide(120), if expected == 0 { 0 } else { expected + 1 });
            assert_eq!(word(136), 2);
            assert_eq!(
                word(132),
                if expected == 0 {
                    Status::Gone
                } else {
                    Status::Ok
                } as i32
            );
            assert_eq!(
                word(160),
                if expected == 2 {
                    Status::Ok
                } else {
                    Status::Gone
                } as i32
            );
            assert_eq!(&m[160..176], &m[176..192]);
            if expected == 2 {
                assert_eq!(wide(152), wide(168));
            }
            assert_eq!(
                word(224),
                if step == 5 {
                    Status::Refused
                } else {
                    Status::Ok
                } as i32
            );
            assert_eq!(seat.refused, step == 5);
            assert_eq!(seat.pending.len(), usize::from(step != 5));
            history.push((m[..232].to_vec(), used, seat.pending.clone(), seat.frame()));
        }
        history
    };
    assert_eq!(run("e8"), run("e193"));
}
