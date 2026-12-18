use super::*;
use serde_json::json;
mod adaptation;
mod construction;
mod cover;
mod diversion;
mod knowledge;
mod missions;
mod procurement;
mod provenance;
mod relay;
mod targeting;
mod tower;
mod visibility;
fn view() -> Value {
    json!({"tick":0,"frame":0,"rally":[8,7],"units":[],"buildings":[],"actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],"maxOrdersPerStep":4,"exploredTerrain":[],"economy":{"credits":5000,"powerOutput":200,"powerDrain":30}})
}
fn advance(v: &mut Value, t: u32) {
    v["tick"] = json!(t);
    v["frame"] = json!(16 * t);
}
fn obj(id: &str, code: &str, x: i32) -> Value {
    json!({"id":id,"type":code,"x":x,"y":7})
}
#[test]
fn deploy_retry_move_then_deploy() {
    let mut b = Bot::default();
    let mut v = view();
    v["units"] = json!([obj("u1", "AMCV", 2)]);
    v["actions"] = json!([{"id":"step","kind":"move","unit":"u1","x":5,"y":9}]);
    assert_eq!(b.decide(&v).unwrap(), ["step"]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["units"] = json!([obj("u7", "AMCV", 5)]);
    v["actions"] = json!([{"id":"d","kind":"deploy","unit":"u7"}]);
    assert_eq!(b.decide(&v).unwrap(), ["d"]);
    advance(&mut v, 2);
    v["buildings"] = json!([obj("y", "GACNST", 5)]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 0);
    assert!(b.decide(&v).unwrap().is_empty());
}
#[test]
fn queue_conflicts_and_budget() {
    let mut v = view();
    v["actions"] = json!([{"id":"p","kind":"produce","category":"building","type":"NAPOWR"},{"id":"b","kind":"produce","category":"building","type":"NAHAND"},{"id":"t","kind":"produce","category":"vehicle","type":"HTNK"}]);
    for (limit, expected) in [(0, vec![]), (1, vec!["p"]), (3, vec!["p", "t"])] {
        v["maxOrdersPerStep"] = json!(limit);
        assert_eq!(Bot::default().decide(&v).unwrap(), expected);
    }
    // A queue with spare depth accepts a different building alongside a
    // vehicle, but not a duplicate of the building already observed.
    v["production"] =
        json!([{"type":"NAPOWR","category":"building","state":"building","progress":0,"queued":0}]);
    assert_eq!(Bot::default().decide(&v).unwrap(), ["b", "t"]);
    // The observed queue depth is capped at four, so a full building queue
    // blocks further building orders while leaving the vehicle lane free.
    v["production"] =
        json!([{"type":"NAPOWR","category":"building","state":"building","progress":0,"queued":3}]);
    assert_eq!(Bot::default().decide(&v).unwrap(), ["t"]);
}
#[test]
fn place_near_ore_and_prefer_candidate_over_guess() {
    let mut v = view();
    v["actions"] = json!([{"id":"far","kind":"place","type":"NAREFN","category":"building","x":20,"y":7},{"id":"near","kind":"place","type":"NAREFN","category":"building","x":5,"y":7}]);
    v["terrain"] = json!([{"x":19,"y":8,"kind":5}]);
    assert_eq!(Bot::default().decide(&v).unwrap(), ["far"]);
    v["terrain"] = json!([]);
    assert_eq!(Bot::default().decide(&v).unwrap(), ["near"]);
}
fn engineer() -> Value {
    let mut v = view();
    v["units"] = json!([obj("u", "ENGINEER", 2)]);
    v["neutralBuildings"] = json!([obj("n", "CAOILD", 8)]);
    v["actions"] = json!([{"id":"c","kind":"capture","unit":"u","target":"n"}]);
    v
}
#[test]
fn capture_requires_observed_change_and_respects_retry() {
    let mut b = Bot::default();
    let mut v = engineer();
    assert_eq!(b.decide(&v).unwrap(), ["c"]);
    assert_eq!(b.tactics.captures, 0);
    advance(&mut v, 1);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 13);
    v["units"][0]["id"] = json!("u9");
    v["actions"][0]["unit"] = json!("u9");
    v["actions"][0]["id"] = json!("retry");
    assert_eq!(b.decide(&v).unwrap(), ["retry"]);
    v = view();
    advance(&mut v, 14);
    v["buildings"] = json!([obj("b", "CAOILD", 8)]);
    b.decide(&v).unwrap();
    assert_eq!(b.tactics.captures, 1);
    advance(&mut v, 15);
    b.decide(&v).unwrap();
    assert_eq!(b.tactics.captures, 1);
}
#[test]
fn denied_claim_timeout_and_recovery() {
    let mut b = Bot::default();
    let mut v = engineer();
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["maxOrdersPerStep"] = json!(1);
    assert_eq!(b.decide(&v).unwrap(), ["c"]);
    advance(&mut v, 60);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 70);
    assert_eq!(b.decide(&v).unwrap(), ["c"]);
    advance(&mut v, 71);
    v["units"] = json!([]);
    b.decide(&v).unwrap();
    assert_eq!(b.tactics.captures, 0);
}
#[test]
fn drone_does_not_regroup_and_cannot_reuse_alias() {
    let mut b = Bot::default();
    let mut v = view();
    v["units"] = json!([obj("d", "DRON", 2)]);
    v["units"][0]["capabilities"] = json!(["march", "attack_march"]);
    v["enemies"] = json!([obj("a", "HARV", 10), obj("b", "E1", 3)]);
    v["actions"] = json!([{"kind":"attack","id":"wrong","unit":"d","target":"b"},{"kind":"attack","id":"right","unit":"d","target":"a"}]);
    assert_eq!(b.decide(&v).unwrap(), ["right"]);
    advance(&mut v, 8);
    v["enemies"] = json!([]);
    v["actions"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 12);
    v["units"][0]["id"] = json!("new");
    assert_eq!(b.decide(&v).unwrap(), ["r:12:march:new:10:7"]);
}
#[test]
fn spy_disguises_before_attempt() {
    let mut v = view();
    let mut b = Bot::default();
    v["units"] = json!([obj("u", "SPY", 3)]);
    v["enemies"] = json!([obj("a", "GAREFN", 8), obj("b", "E1", 7)]);
    v["enemies"][0]["category"] = json!("building");
    v["actions"] = json!([{"id":"mask","kind":"disguise","unit":"u","target":"b"},{"id":"enter","kind":"infiltrate","unit":"u","target":"a"}]);
    assert_eq!(b.decide(&v).unwrap(), ["mask"]);
    advance(&mut v, 1);
    assert_eq!(b.decide(&v).unwrap(), ["enter"]);
}
#[test]
fn no_immune_focus_or_unavailable_drop() {
    let mut v = view();
    v["units"] = json!([obj("u", "YURI", 4), obj("v", "DESO", 3)]);
    v["enemies"] = json!([obj("a", "HARV", 8), obj("b", "DRON", 7)]);
    v["actions"] = json!([{"id":"one","kind":"attack","unit":"u","target":"a"},{"id":"two","kind":"attack","unit":"v","target":"b"}]);
    v["superweaponTimers"] = json!([{"type":"ParaDropSpecial","state":"ready"}]);
    assert!(Bot::default().decide(&v).unwrap().is_empty());
    v["superweapons"] = json!([{"type":"ParaDropSpecial","target":"cell"},{"type":"AmericanParaDropSpecial","target":"cell"}]);
    assert_eq!(
        Bot::default().decide(&v).unwrap(),
        ["r:0:superweapon:ParaDropSpecial:8:7"]
    );
}
#[test]
fn map_hash_and_start_are_required() {
    let h = "a".repeat(64);
    let key = format!("{h}-{h}");
    let v = json!({"schema":1,"source":h,"rules":h,"starts":{"0":[10,7],"6":[45,7]},"regions":[{"cell":[20,7]}],"tech":[["CAOILD",12,9]]});
    assert!(atlas::Atlas::parse(&v, "other").is_err());
    let mut map = atlas::Atlas::parse(&v, &key).unwrap();
    assert!(map.bind(Cell(11, 7)).is_err());
    map.bind(Cell(10, 7)).unwrap();
    assert_eq!(map.opposite, Some(Cell(45, 7)));
}
#[test]
fn frontier_stops_at_water_and_slots_compress() {
    let mut v = view();
    v["buildings"] = json!([obj("u", "GACNST", 1)]);
    v["exploredTerrain"] = json!([{"x":1,"y":7,"cells":"ggggigggg"},{"x":3,"y":8,"cells":"g"}]);
    let mut map = geography::Geography::default();
    map.update(&World::read(&v).unwrap());
    assert_eq!(map.frontier(Cell(1, 7), Cell(10, 7)), Some(Cell(4, 7)));
    assert_eq!(map.slot(Cell(1, 7), Cell(3, 7), 1), Cell(3, 8));
    assert_eq!(map.slot(Cell(1, 7), Cell(4, 7), 1), Cell(4, 7));
    assert!(!map.walk(Cell(-1, 0)));
}
#[test]
fn malformed_world_fails_closed() {
    let mut v = view();
    v["terrain"] = Value::Null;
    assert!(World::read(&v).is_err());
    v = view();
    v["units"] = json!([obj("a", "E1", 0), obj("a", "E1", 1)]);
    assert!(World::read(&v).is_err());
    v["units"] = json!([obj("a", "E1", 512)]);
    assert!(World::read(&v).is_err());
}
#[test]
fn learn_log_does_not_alter_decisions_and_records_modules() {
    let path = std::env::temp_dir().join(format!(
        "ares-bot-learn-{}-{:?}.jsonl",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_file(&path);
    let mut base = Bot::default();
    let mut logged = Bot {
        learn_log: Some(learn::LearnLog::create_new(path.clone()).unwrap()),
        ..Default::default()
    };
    let mut v0 = view();
    v0["units"] = json!([obj("u1", "AMCV", 2)]);
    v0["actions"] = json!([{"id":"step","kind":"move","unit":"u1","x":5,"y":9}]);
    let mut v1 = view();
    advance(&mut v1, 1);
    v1["buildings"] = json!([obj("y", "GACNST", 5)]);
    v1["actions"] = json!([{"id":"p","kind":"produce","category":"building","type":"NAPOWR"}]);

    for step in [&v0, &v1] {
        assert_eq!(base.decide(step).unwrap(), logged.decide(step).unwrap());
    }
    drop(logged);

    let text = std::fs::read_to_string(&path).unwrap();
    let rows: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[0]["meta"].is_object());
    assert!(rows[1].get("meta").is_none());
    let mask0 = rows[0]["modules_mask"].as_array().unwrap();
    assert!(mask0.iter().any(|w| w.as_u64().unwrap() != 0));
    // Guard leaves thread-local trace/ledger inactive after decide().
    assert_eq!(options::finish_module_trace(), [0; 3]);
    assert!(!learn::finish_ledger().active);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn bot_decide_seeds_operations_with_previous_tick_strategist_outputs() {
    let book_cfg = "[General]\nBuildSpeed=.7\nMultipleFactory=.6\n[VehicleTypes]\n9=HTNK\n[BuildingTypes]\n3=NACNST\n4=NAWEAP\n5=NAREFN\n6=GACNST\n[NACNST]\nCost=3000\nFactory=BuildingType\n[GACNST]\nConstructionYard=yes\nCost=3000\nArmor=wood\nStrength=1000\nFactory=BuildingType\n[NAWEAP]\nCost=1800\nPower=-20\nFactory=UnitType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[HTNK]\nPrimary=Gun\nCost=900\nArmor=heavy\nStrength=440\nSpeed=6\n[Gun]\nDamage=90\nROF=45\nRange=5\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1";

    let mut frame0 = view();
    frame0["frame"] = json!(6400);
    frame0["tick"] = json!(400);
    frame0["rally"] = json!([40, 20]);
    frame0["buildings"] = json!([
        {"id":"yard","type":"NACNST","category":"building","x":8,"y":20,"health":100},
        {"id":"weap","type":"NAWEAP","category":"building","x":11,"y":20,"health":100},
        {"id":"refn","type":"NAREFN","category":"building","x":14,"y":20,"health":100}
    ]);
    let mut units = Vec::new();
    for i in 0..7 {
        units.push(json!({
            "id": format!("u{i}"), "type": "HTNK", "category": "vehicle",
            "x": 10 + i % 4, "y": 18 + i / 4, "health": 100,
            "capabilities": ["march", "attack_march", "guard"]
        }));
    }
    frame0["units"] = json!(units);
    frame0["enemies"] = json!([
        {"id":"eb","type":"GACNST","owner":"red","category":"building","x":80,"y":20,"health":100},
        {"id":"e0","type":"HTNK","owner":"red","category":"vehicle","x":78,"y":22,"health":100},
        {"id":"e1","type":"HTNK","owner":"red","category":"vehicle","x":79,"y":22,"health":100},
        {"id":"e2","type":"HTNK","owner":"red","category":"vehicle","x":80,"y":22,"health":100},
        {"id":"e3","type":"HTNK","owner":"red","category":"vehicle","x":81,"y":22,"health":100},
        {"id":"e4","type":"HTNK","owner":"red","category":"vehicle","x":82,"y":22,"health":100},
        {"id":"e5","type":"HTNK","owner":"red","category":"vehicle","x":83,"y":22,"health":100}
    ]);
    frame0["exploredTerrain"] = json!(
        (1..40)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(90)}))
            .collect::<Vec<_>>()
    );
    frame0["economy"] = json!({"credits": 10000, "powerOutput": 200, "powerDrain": 40});

    let mut frame1 = frame0.clone();
    frame1["tick"] = json!(401);
    frame1["frame"] = json!(6416);

    let run_two_ticks = |args: &[&str], tag: &str| {
        let diag_path = std::env::temp_dir().join(format!(
            "ares-bot-tick-order-{tag}-{}-{:?}.jsonl",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&diag_path);
        let mut policy = options::Options::parse(args.iter().map(std::ffi::OsString::from))
            .unwrap()
            .policy;
        policy.record_economy = true;
        let mut bot = Bot {
            book: rules::tests::compile(book_cfg),
            policy,
            diagnostics: Some(std::fs::File::create_new(&diag_path).unwrap()),
            ..Default::default()
        };
        bot.decide(&frame0).unwrap();
        let alloc_after_tick1 = bot.strategist.last_allocation().clone();
        bot.decide(&frame1).unwrap();
        drop(bot);

        let text = std::fs::read_to_string(&diag_path).unwrap();
        let rows: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let _ = std::fs::remove_file(&diag_path);
        (alloc_after_tick1, rows)
    };

    // With urgency threshold lowered to 0, strategist emits gate scale 7200 (< 10000) on tick 1.
    // Tick 2 operations must see tick 1's allocation and lower the assault threshold.
    let (alloc_active, rows_active) = run_two_ticks(
        &[
            "--tune",
            "director.gate_urgent_threshold_bps=0",
            "--tune",
            "director.gate_urgent_bps=7200",
            "--tune",
            "operations.requirement_pct=100",
            "--tune",
            "operations.minimum_units=0",
            "--tune",
            "operations.sticky_assault_units=64",
            "--tune",
            "operations.sticky_accepted_min=64",
            "--tune",
            "fronts.gate_risk_pct=100",
        ],
        "active",
    );
    assert_eq!(alloc_active.muster_gate_scale_bps, 7200);
    assert_eq!(rows_active.len(), 2);
    assert_eq!(rows_active[0]["operation"]["assault"], false);
    assert_eq!(rows_active[1]["operation"]["assault"], true);

    // Negative counterexample: ablating macro-director keeps tick 1 allocation at Default and tick 2 assault false.
    let (alloc_ablated, rows_ablated) = run_two_ticks(
        &[
            "--ablate",
            "macro-director",
            "--tune",
            "director.gate_urgent_threshold_bps=0",
            "--tune",
            "director.gate_urgent_bps=7200",
            "--tune",
            "operations.sticky_assault_units=64",
            "--tune",
            "operations.sticky_accepted_min=64",
        ],
        "ablated",
    );
    assert_eq!(alloc_ablated, Default::default());
    assert_eq!(rows_ablated.len(), 2);
    assert_eq!(rows_ablated[0]["operation"]["assault"], false);
    assert_eq!(rows_ablated[1]["operation"]["assault"], false);
}
