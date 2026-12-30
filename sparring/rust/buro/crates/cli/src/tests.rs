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
fn mode_survives_missing_snapshots_and_rule_deltas() {
    for mode_only in [true, false] {
        for (id, expected) in [
            ("battle", options::MatchMode::Standard),
            ("meatgrind", options::MatchMode::Standard),
            ("navalwar", options::MatchMode::NavalWar),
            ("megawealth", options::MatchMode::Megawealth),
        ] {
            let mut bot = Bot {
                mode_only,
                ..Default::default()
            };
            let mut v = view();
            let mut info = json!({
                "mode": {"domain":"yr","id":id}, "revision":1, "effectiveFrame":0,
                "currentOptions":{"shortGame":true,"superWeapons":true,"mcvRedeploy":true},
                "typeRules":[]
            });
            v["matchInfo"] = info.clone();
            bot.decide(&v).unwrap();
            assert_eq!(bot.policy.mode, expected, "opening {id}");
            assert_eq!(bot.policy.short_game, (!mode_only).then_some(true));
            advance(&mut v, 1);
            v.as_object_mut().unwrap().remove("matchInfo");
            bot.decide(&v).unwrap();
            assert_eq!(bot.policy.mode, expected, "no update {id}");
            advance(&mut v, 2);
            info.as_object_mut().unwrap().remove("mode");
            info["baseRevision"] = json!(1);
            info["revision"] = json!(2);
            info["effectiveFrame"] = json!(32);
            v["matchInfo"] = info;
            bot.decide(&v).unwrap();
            assert_eq!(bot.policy.mode, expected, "rules delta {id}");
        }
    }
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
fn drone_at_the_bank() -> Value {
    let mut v = view();
    v["buildings"] = json!([obj("home", "NACNST", 2)]);
    v["units"] = json!([obj("d", "DRON", 3)]);
    v["enemies"] = json!([obj("first", "HARV", 15)]);
    v["actions"] = json!([{"kind":"attack","id":"far","unit":"d","target":"first"}]);
    v["exploredTerrain"] = json!([{"x":2,"y":7,"cells":"000000222220000000"}]);
    v
}

#[test]
fn a_soviet_drone_releases_an_unreachable_naval_target() {
    let mut v = drone_at_the_bank();
    let mut b = Bot::default();
    b.policy.mode = crate::options::MatchMode::NavalWar;
    let first = b.decide(&v).unwrap();
    assert!(first.is_empty(), "distant miner across water: {first:?}");

    advance(&mut v, 1);
    v["enemies"][0]["x"] = json!(6);
    v["actions"][0]["id"] = json!("near");
    assert_eq!(b.decide(&v).unwrap(), ["near"]);

    // The first target leaves our beach but is still close to its old
    // location. Release it immediately and take the local offer instead.
    advance(&mut v, 2);
    v["enemies"] = json!([obj("new", "HARV", 14), obj("local", "HTNK", 7)]);
    v["actions"] = json!([
        {"kind":"attack","id":"other","unit":"d","target":"new"},
        {"kind":"attack","id":"engage","unit":"d","target":"local"}
    ]);
    assert_eq!(b.decide(&v).unwrap(), ["engage"]);
}

#[test]
fn a_soviet_drone_still_has_the_shot_across_a_narrow_inlet() {
    for specialist in [true, false] {
        let mut v = drone_at_the_bank();
        let mut b = Bot::default();
        if !specialist {
            b.policy = crate::options::Options::parse(["--ablate".into(), "specials".into()])
                .unwrap()
                .policy;
        }
        b.policy.mode = crate::options::MatchMode::NavalWar;
        v["exploredTerrain"][0]["cells"] = json!("000220000000000000");
        assert!(b.decide(&v).unwrap().is_empty(), "no path to the far miner");
        advance(&mut v, 1);
        v["enemies"][0]["x"] = json!(7);
        v["actions"] = json!([]);
        assert!(b.decide(&v).unwrap().is_empty(), "no current shot");
        advance(&mut v, 2);
        v["actions"] = json!([{"kind":"attack","id":"jump","unit":"d","target":"first"}]);
        assert_eq!(b.decide(&v).unwrap(), ["jump"]);
    }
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
        "buro-bot-learn-{}-{:?}.jsonl",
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
    assert_eq!(
        options::finish_module_trace(),
        options::ModuleMask::default()
    );
    assert!(!learn::finish_ledger().active);
    let _ = std::fs::remove_file(&path);
}
