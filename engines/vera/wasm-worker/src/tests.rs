use super::{abi::*, model::BotView, seat::Seat};
use vera20k_wasm_ext::{self as upstream, Area, Order, Query, SimHost, Status};

fn view() -> BotView {
    serde_json::from_str(include_str!("../../../../tests/protocol/moon-opening.json")).unwrap()
}

#[test]
fn combat_and_cell_samples_are_snapshot_local() {
    let mut seat = Seat::default();
    let mut v = view();
    v.terrain_status = Some(1);
    v.explored_terrain = Some(vec![super::model::ExploredRow { x:4, y:3, cells:"g0g".into() }]);
    v.obstacles = Some(vec![3 * GRID_SIDE + 5, 2048, 3 * GRID_SIDE + 6, 1024]);
    v.units[0].weapon_ready = Some(true);
    v.units[0].experience = Some(137);
    v.units[0].target_x = Some(4);
    v.units[0].target_y = Some(3);
    v.terrain = serde_json::from_value(serde_json::json!([
        {"x":4,"y":3,"kind":5,"ore":300,"siteFlags":256,"deckZone":3,"bridgeDeck":2,"height":2,"passable":9,"zones":[7]}
    ])).unwrap();
    v.order_results = serde_json::from_value(serde_json::json!([
        {"tick":0,"index":1,"status":"refused","reason":"unknown_action"},
        {"tick":0,"index":2,"status":"admitted","event":"OrderRefused","eventReason":"CannotPlace"}
    ])).unwrap();
    seat.observe(v).unwrap();
    let pos = 3 * GRID_SIDE + 4;
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_SITE + pos).unwrap().0, "ra-arena/site-v1/256");
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_DECKZONE + pos).unwrap().0, "ra-arena/site-v1/3");
    assert_ne!(seat.name_of(NAME_STRING, VISUAL_OBSTACLE + 2).unwrap().1, Status::Ok);
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_OBSTACLE + 1).unwrap().0, "ra-arena/obstacle-v1/1024");
    let cell = REF_CELL | (4 << 16) | 3;
    assert_eq!(seat.get(1, PROP_TARGET).unwrap(), (cell, Status::Ok));
    assert_eq!(seat.get(1, PROP_EXPERIENCE).unwrap(), (137, Status::Ok));
    for (prop, value) in [(PROP_ORE,300),(PROP_HEIGHT,2),(PROP_PASSABLE_FOOT,1),
                          (PROP_PASSABLE_FLOAT,0),(PROP_ZONE_NORMAL,7)] {
        assert_eq!(seat.get(cell, prop).unwrap(), (value, Status::Ok));
    }
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_DECK + 3 * GRID_SIDE + 4).unwrap().0, "ra-arena/deck-v1/2");
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_RECEIPT + 1).unwrap().0, "0\t2\tadmitted\t\tOrderRefused\tCannotPlace");
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_RECEIPT).unwrap().0, "0\t1\trefused\tunknown_action\t\t");
    seat.observe(view()).unwrap();
    for key in [VISUAL_SITE + pos, VISUAL_DECKZONE + pos, VISUAL_OBSTACLE, VISUAL_SURVEY] {
        assert_ne!(seat.name_of(NAME_STRING, key).unwrap().1, Status::Ok);
    }
    assert_ne!(seat.get(cell, PROP_ORE).unwrap().1, Status::Ok);
    assert!(seat.name_of(NAME_STRING, VISUAL_RECEIPT).unwrap().0.is_empty());
    assert!(seat.name_of(NAME_STRING, VISUAL_RECEIPT + 1).unwrap().0.is_empty());
}

#[test]
fn visible_samples_are_snapshot_local() {
    let mut seat = Seat::default();
    let mut v = view();
    v.enemy_projectiles = Some(vec![super::model::VisibleProjectile { x:128, y:240, z:32 }]);
    v.enemy_superweapon_timers = Some(vec![super::model::PublicTimer {
        player:"red".into(), type_:"SW".into(), display_seconds_remaining:17,
    }]);
    seat.observe(v).unwrap();
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_PROJECTILE).unwrap().0, "128\t240\t32");
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_TIMER).unwrap().0, "red\tSW\t17");
    seat.observe(view()).unwrap();
    assert!(seat.name_of(NAME_STRING, VISUAL_PROJECTILE).unwrap().0.is_empty());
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
    assert!(seat.pending.is_empty());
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
fn refusal_preserves_valid_orders_and_checks_expanded_count() {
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
    assert_eq!(seat.pending, ["a0_0"]);
    seat.observe(v).unwrap();
    order.units.push(2);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty());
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
    assert_eq!(seat.pending, ["a0_0"]);
    seat.observe(v.clone()).unwrap();
    order.units.push(1);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    assert!(seat.pending.is_empty());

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
    assert_eq!(seat.pending, ["a", "b"]);
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["c"]);

    v.production = serde_json::from_value(serde_json::json!([
        {"category":"building","type":"PWR","progress":100,"state":"ready","queued":0}
    ])).unwrap();
    v.placeable = Some(vec![crate::model::PlacementIndex { type_: "PWR".into(), category: "building".into(), keys: vec![2052, 2054] }]);
    let tick = v.tick;
    order.target = REF_CELL | (4 << 16) | 4;
    v.production[0].state = "building".into();
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    order.target = REF_CELL | (3 << 16) | 4;
    v.production[0].state = "ready".into();
    seat.observe(v).unwrap();
    let mut q = query();
    q.scope = SCOPE_CELLS;
    q.type_ref = power;
    q.area = Area::Circle { cell: order.target, radius: 256 };
    q.clauses.push(upstream::Clause { subject: upstream::ClauseSubject::Property(PROP_PLACEABLE), op: upstream::Op::Eq, value: 1 });
    let (page, status) = seat.find(&q, 1).unwrap();
    assert_eq!(status, Status::Ok);
    assert_eq!(page.found[0].1, order.target);
    q.after = page.resume.unwrap();
    let (page, _) = seat.find(&q, 8).unwrap();
    assert_eq!(page.found.len(), 1);
    order.target = page.found[0].1;
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, [format!("r:{tick}:place:PWR:4:4")]);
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
            "map":{"name":"XMP02T2.MAP","width":64,"height":64,"coordinates":"rx-ry","theater":"SNOW"},
            "mode":{"domain":"yr","id":"duel","modeClass":"ManBattle","originalRow":6},
            "competitorSeats":2,"role":"competitor","initialOptions":options,"currentOptions":options,
            "rulesState":"partial","typeRules":[{"code":code,"price":500,"power":-10,"access":"allowed",
                "speedType":1,"movementZone":2,"foundation":[0,0,-1,2],"landCosts":[1000,0],
                "adjacent":3,"baseProvider":true,"speed":6,"sight":8,"primaryDamage":33,"primaryRange":1280,"primaryRof":45}],
            "objectiveState":"none","objectives":[]
        })).unwrap());
        v
    };
    seat.observe(snapshot(1, None, "PWR")).unwrap();
    let (id, status) = seat.lookup(NAME_TECHNO_TYPE, "PWR").unwrap();
    assert_eq!(status, Status::Ok);
    let slot = RULE_BASE + id * RULE_STRIDE;
    for (offset, n) in [(RULE_SPEED_TYPE, 1), (RULE_MOVEMENT_ZONE, 2), (RULE_FOUNDATION, 4),
        (RULE_LAND_COSTS + 1, 1000), (RULE_BASE_PROVIDER, 1), (RULE_ADJACENT, 3)] {
        assert_eq!(seat.name_of(NAME_STRING, slot + offset).unwrap().0, format!("ra-arena/type-v1/PWR/{n}"));
    }
    assert_eq!(seat.name_of(NAME_STRING, VISUAL_FOUNDATION + id * 65536 + 2).unwrap().0, "ra-arena/type-v1/PWR/-1");
    let key = "ra-arena/match-info-v1/allowed/PWR";
    let (string_id, found) = seat.lookup(NAME_STRING, key).unwrap();
    assert_eq!(found, Status::Ok);
    assert_eq!(seat.name_of(NAME_STRING, string_id).unwrap().0, key);
    let pwr = REF_TYPE | id as i64;
    seat.observe(view()).unwrap();
    assert_eq!(seat.get(pwr, PROP_COST).unwrap(), (500, Status::Ok));
    assert_eq!(seat.get(pwr, PROP_POWER).unwrap(), (-10, Status::Ok));
    assert_eq!(seat.get(pwr, PROP_SPEED).unwrap(), (6, Status::Ok));
    let (weapon, status) = seat.get(pwr, PROP_PRIMARY_WEAPON).unwrap();
    assert_eq!(status, Status::Ok);
    for (prop, value) in [(PROP_DAMAGE, 33), (PROP_RANGE, 1280), (PROP_ROF, 45)] {
        assert_eq!(seat.get(weapon, prop).unwrap(), (value, Status::Ok));
    }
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
fn coordinate_fire_obeys_actor_grants() {
    let mut seat = Seat::default();
    let mut v = view();
    v.explored_terrain = Some(vec![]);
    v.units[0].capabilities = Some(vec!["fire_ground".into()]);
    seat.observe(v).unwrap();
    let order = Order { kind: CMD_FORCE_ATTACK_CELL, target: REF_CELL | (93 << 16) | 106,
        value: 0, units: vec![1] };
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["r:0:fire_ground:u1:93:106"]);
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
            assert_eq!(seat.pending.len(), usize::from(step != 5));
            history.push((m[..232].to_vec(), used, seat.pending.clone(), seat.frame()));
        }
        history
    };
    assert_eq!(run("e8"), run("e193"));
}

#[test]
fn own_state_and_direct_board_are_seat_local() {
    let mut v = view();
    v.units = serde_json::from_value(serde_json::json!([
        {"id":"u1", "x":4, "y":5, "category":"infantry", "mission":"Area_Guard", "moving":false,
         "capabilities":["board"]},
        {"id":"u2", "x":5, "y":5, "category":"naval", "capacity":12, "occupants":0,
         "destinationX":8, "destinationY":9, "moving":true},
        {"id":"u3", "x":7, "y":5, "category":"aircraft", "ammo":0}
    ])).unwrap();
    v.actions.clear();
    let mut seat = Seat::default();
    seat.observe(v).unwrap();
    assert_eq!(seat.get(1, PROP_MISSION).unwrap(), (11, Status::Ok));
    assert_eq!(seat.get(1, PROP_MOVING).unwrap(), (0, Status::Ok));
    assert_eq!(seat.get(2, PROP_DESTINATION).unwrap(), (REF_CELL | (8 << 16) | 9, Status::Ok));
    assert_eq!(seat.get(1, PROP_DESTINATION).unwrap().1, Status::Unsupported);
    assert_eq!(seat.get(3, PROP_AMMO).unwrap(), (0, Status::Ok));
    let order = Order { kind: CMD_ENTER, units: vec![1], target: 2, value: 0 };
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["r:0:board:u1:u2"]);
}

#[test]
fn player_order_matrix_resolves_only_current_seat_offers() {
    let mut v = view();
    v.units[0].capabilities = Some(
        [
            "move_target",
            "guard",
            "guard_cell",
            "guard_target",
            "scatter",
            "plant_c4",
            "garrison",
            "enter",
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    v.units[0].veterancy = Some(3);
    v.units[0].cargo = Some(6);
    v.units[0].occupants = Some(1);
    v.units[0].capacity = Some(12);
    v.units[0].passenger_size_used = Some(3);
    v.buildings = serde_json::from_value(serde_json::json!([{
        "id":"u2", "category":"building", "x":5,"y":6,"occupants":2,"capacity":5,
        "capabilities":["set_rally","primary_factory"]
    }]))
    .unwrap();
    v.enemies = serde_json::from_value(serde_json::json!([
        {"id":"e1","category":"building","x":7,"y":8}
    ]))
    .unwrap();
    v.actions = serde_json::from_value(serde_json::json!([
        {"id":"attack","kind":"attack","unit":"u1","target":"e1"},
        {"id":"capture","kind":"capture","unit":"u1","target":"e1"},
        {"id":"hold","kind":"hold","type":"ABC","category":"vehicle"},
        {"id":"resume","kind":"resume","type":"ABC","category":"vehicle"},
        {"id":"cancel","kind":"cancel","type":"ABC","category":"vehicle"},
        {"id":"undeploy","kind":"undeploy","unit":"u2"},
        {"id":"repair","kind":"repair","unit":"u2"},
        {"id":"sell","kind":"sell","unit":"u2"},
        {"id":"unload","kind":"unload","unit":"u1"},
        {"id":"wall","kind":"sell_wall","x":7,"y":8},
        {"id":"wrong","kind":"force_attack","unit":"u1","x":7,"y":8,"target":"e1"},
        {"id":"force","kind":"force_attack","unit":"u1","x":7,"y":8},
        {"id":"ore","kind":"harvest","unit":"u1","x":7,"y":8},
        {"id":"deploy","kind":"deploy","unit":"u1"}
    ]))
    .unwrap();
    let mut seat = Seat::default();
    seat.observe(v.clone()).unwrap();
    let ty = REF_TYPE | i64::from(seat.lookup(NAME_TECHNO_TYPE, "ABC").unwrap().0);
    assert_eq!(seat.get(1, PROP_STORAGE).unwrap(), (6, Status::Ok));
    assert_eq!(seat.get(1, PROP_RANK).unwrap(), (2, Status::Ok));
    assert_eq!(seat.get(1, PROP_PASSENGER_COUNT).unwrap(), (1, Status::Ok));
    assert_eq!(seat.get(1, PROP_TRANSPORT_SPACE_LEFT).unwrap(), (9, Status::Ok));
    assert_eq!(seat.get(2, PROP_PASSENGER_COUNT).unwrap(), (2, Status::Ok));
    assert_eq!(
        seat.get(2, PROP_TRANSPORT_SPACE_LEFT).unwrap(),
        (3, Status::Ok)
    );
    let cell = REF_CELL | (7 << 16) | 8;
    for (kind, actor, target, value, expected) in [
        (1, 1, 3, 0, "r:0:move_target:u1:e1"),
        (3, 1, 3, 0, "attack"),
        (5, 1, 0, 0, "r:0:guard:u1"),
        (5, 1, cell, 0, "r:0:guard_cell:u1:7:8"),
        (5, 1, 2, 0, "r:0:guard_target:u1:u2"),
        (7, 2, 0, 0, "undeploy"),
        (8, 2, cell, 0, "r:0:set_rally:u2:7:8"),
        (9, 0, 0, ty, "resume"),
        (10, 0, 0, ty, "hold"),
        (11, 0, 0, ty, "cancel"),
        (13, 2, 0, 0, "sell"),
        (14, 2, 0, 0, "repair"),
        (16, 1, 0, 0, "unload"),
        (17, 1, 3, 0, "capture"),
        (17, 1, 2, 0, "r:0:garrison:u1:u2"),
        (18, 1, 3, 0, "r:0:plant_c4:u1:e1"),
        (21, 1, cell, 0, "force"),
        (22, 0, cell, 0, "wall"),
        (23, 1, 0, 0, "r:0:scatter:u1"),
        (24, 2, 0, 0, "r:0:primary_factory:u2"),
        (25, 1, 2, 0, "r:0:enter:u1:u2"),
        (26, 1, cell, 0, "ore"),
        (20, 1, 0, 0, "deploy"),
        (15, 2, 0, 0, ""),
        (5, 1, 3, 0, ""),
        (25, 1, 3, 0, ""),
        (18, 1, 2, 0, ""),
        (21, 1, 3, 0, ""),
        (22, 1, cell, 0, ""),
        (13, 3, 0, 0, ""),
        (10, 0, 0, 0, ""),
        (23, 1, cell, 0, ""),
        (3, 1, 2, 0, ""),
        (1, 1, 1, 0, ""),
        (7, 2, cell, 0, ""),
    ] {
        if kind == 20 {
            v.units[0].category = Some("infantry".into());
        }
        seat.observe(v.clone()).unwrap();
        let order = Order {
            kind,
            target,
            value,
            units: if actor == 0 { vec![] } else { vec![actor] },
        };
        let status = seat.order(REF_HOUSE, &order).unwrap();
        if expected.is_empty() {
            assert_eq!(status, Status::Refused, "{kind}");
            assert!(seat.pending.is_empty());
        } else {
            assert_eq!(status, Status::Ok, "{kind}");
            assert_eq!(seat.pending, [expected]);
        }
    }
    for (kind, candidate) in [
        (CMD_CAPTURE_BUILDING, "infiltrate"),
        (CMD_CAPTURE_BUILDING, "engineer_repair"),
        (CMD_ATTACK, "disguise"),
        (CMD_ATTACK, "repair_vehicle"),
        (CMD_ATTACK, "force_attack"),
        (CMD_ENTER, "board"),
    ] {
        v.actions = serde_json::from_value(serde_json::json!([{
            "id":"offered","kind":candidate,"unit":"u1","target":"u2"
        }])).unwrap();
        seat.observe(v.clone()).unwrap();
        let order = Order { kind, units: vec![1], target: 2, value: 0 };
        assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
        assert_eq!(seat.pending, ["offered"]);
    }
}

#[test]
fn own_super_handles_survive_cooldown_but_not_revocation() {
    let mut v = view();
    v.superweapons = serde_json::from_value(serde_json::json!([
        {"type":"Drop","target":"cell"},{"type":"Storm","target":"none"}
    ]))
    .unwrap();
    let mut seat = Seat::default();
    seat.observe(v.clone()).unwrap();
    let mut q = query();
    q.scope = SCOPE_SUPER_WEAPONS;
    let (page, status) = seat.find(&q, 1).unwrap();
    assert_eq!(status, Status::Ok);
    assert_eq!(page.found, [(1, REF_SUPER | 1)]);
    q.after = 2;
    assert_eq!(seat.find(&q, 2).unwrap().0.found, [(2, REF_SUPER | 2)]);
    q.owner = REF_HOUSE | 1;
    assert_eq!(seat.find(&q, 2).unwrap().1, Status::Refused);
    let drop = REF_SUPER_TYPE | 1;
    let grant = REF_SUPER | 1;
    assert_eq!(seat.get(grant, PROP_TYPE).unwrap(), (drop, Status::Ok));
    assert_eq!(
        seat.get(grant, PROP_OWNER).unwrap(),
        (REF_HOUSE, Status::Ok)
    );
    assert_eq!(
        seat.lookup(NAME_SUPER_WEAPON, "Drop").unwrap(),
        (1, Status::Ok)
    );
    assert_eq!(seat.name_of(NAME_SUPER_WEAPON, 1).unwrap().0, "Drop");
    let order = Order {
        kind: 19,
        units: vec![],
        target: REF_CELL | (509 << 16) | 3,
        value: drop,
    };
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["r:0:superweapon:Drop:509:3"]);
    let storm = Order {
        kind: 19,
        units: vec![],
        target: REF_CELL,
        value: REF_SUPER_TYPE | 2,
    };
    assert_eq!(seat.order(REF_HOUSE, &storm).unwrap(), Status::Refused);
    assert_eq!(seat.pending, ["r:0:superweapon:Drop:509:3"]);
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.order(REF_HOUSE, &storm).unwrap(), Status::Ok);
    assert_eq!(seat.pending, ["r:0:superweapon:Storm"]);
    for (target, value) in [
        (0, drop),
        (REF_CELL | 512, drop),
        (REF_CELL, REF_TYPE | 1),
        (REF_CELL, grant),
        (REF_CELL | 1, REF_SUPER_TYPE | 2),
    ] {
        seat.observe(v.clone()).unwrap();
        assert_eq!(
            seat.order(
                REF_HOUSE,
                &Order {
                    kind: 19,
                    units: vec![],
                    target,
                    value
                }
            )
            .unwrap(),
            Status::Refused
        );
    }
    v.superweapons = None;
    v.superweapon_timers = serde_json::from_value(serde_json::json!([
        {"type":"Drop","state":"charging","framesRemaining":57}
    ]))
    .unwrap();
    seat.observe(v.clone()).unwrap();
    assert_eq!(seat.get(grant, PROP_READY).unwrap(), (0, Status::Ok));
    assert_eq!(
        seat.get(grant, PROP_CHARGE_PERCENT).unwrap().1,
        Status::Unsupported
    );
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
    v.superweapon_timers = None;
    seat.observe(v).unwrap();
    assert_eq!(seat.get(grant, PROP_READY).unwrap().1, Status::Gone);
    assert_eq!(
        seat.lookup(NAME_SUPER_WEAPON, "Drop").unwrap().1,
        Status::NotFound
    );
    assert_eq!(seat.order(REF_HOUSE, &order).unwrap(), Status::Refused);
}

#[test]
fn public_roster_and_filters_do_not_grant_another_viewpoint() {
    let mut seat = Seat::default();
    let mut v = view();
    let mut contact = v.units[0].clone();
    contact.id = "enemy".into();
    contact.owner = Some("B".into());
    v.enemies.push(contact);
    v.players = serde_json::from_value(serde_json::json!([
        {"name":"A","country":"Americans","human":false,"own":true,"defeated":false},
        {"name":"B","country":"British","human":true,"own":false,"defeated":false}
    ]))
    .unwrap();
    v.production.push(crate::model::Production {
        category: "vehicle".into(),
        type_: "AMCV".into(),
        queued: 2,
        state: "building".into(),
        progress: 5,
    });
    seat.observe(v.clone()).unwrap();
    let mut q = query();
    q.scope = SCOPE_HOUSES;
    let rival = REF_HOUSE | 1;
    assert_eq!(seat.find(&q, 1).unwrap().0.found, [(0, REF_HOUSE)]);
    q.after = 1;
    assert_eq!(seat.find(&q, 1).unwrap().0.found, [(1, rival)]);
    assert_eq!(
        seat.get(rival, PROP_COUNTRY).unwrap(),
        (REF_COUNTRY_TYPE | 2, Status::Ok)
    );
    assert_eq!(seat.name_of(NAME_COUNTRY, 2).unwrap().0, "British");
    assert_eq!(seat.get(rival, PROP_MONEY).unwrap().1, Status::Unsupported);
    assert!(seat.has_kind(TABLE_NAME_KIND, NAME_COUNTRY));
    assert!(!seat.has_kind(TABLE_ACTION, 1));
    let eq = |prop, value| upstream::Clause {
        subject: upstream::ClauseSubject::Property(prop),
        op: upstream::Op::Eq,
        value,
    };
    q = query();
    q.owner = rival;
    q.area = Area::Rect {
        cell: REF_CELL | (10 << 16) | 9,
        width: 1,
        height: 1,
    };
    q.clauses = vec![eq(PROP_RELATION, RELATION_ENEMY), eq(PROP_VISIBLE, 1)];
    assert_eq!(seat.find(&q, 4).unwrap().0.found, [(2, 2)]);
    q.area = Area::Rect {
        cell: REF_CELL | (9 << 16) | 9,
        width: 1,
        height: 1,
    };
    assert!(seat.find(&q, 4).unwrap().0.found.is_empty());
    q.viewpoint = rival;
    assert_eq!(seat.find(&q, 4).unwrap().1, Status::Refused);
    q.viewpoint = 0;
    assert_eq!(seat.find(&q, 4).unwrap().1, Status::Unsupported);
    q = query();
    q.scope = SCOPE_TYPES;
    q.type_ref = REF_TYPE | i64::from(u32::MAX);
    q.clauses = vec![eq(PROP_PRODUCTION_QUEUED, 3)];
    assert_eq!(seat.find(&q, 4).unwrap().0.found, [(1, REF_TYPE | 1)]);
    q.viewpoint = 0;
    assert_eq!(seat.find(&q, 4).unwrap().1, Status::Unsupported);
    v.players = None;
    v.enemies.clear();
    seat.observe(v).unwrap();
    assert_eq!(seat.get(rival, PROP_COUNTRY).unwrap().1, Status::Gone);
    assert_eq!(seat.get(2, PROP_OWNER).unwrap().1, Status::Gone);
    q = query();
    q.owner = rival;
    assert_eq!(seat.find(&q, 4).unwrap().1, Status::Refused);
}
