use super::*;
use crate::rules::tests::compile;

fn actor(id: &str, code: &str, x: i32) -> Value {
    json!({"id":id,"type":code,"x":x,"y":7,"category":"vehicle","health":100,"capabilities":["march"]})
}
fn deploy(id: &str, unit: &str) -> Value {
    json!({"id":id,"kind":"deploy","unit":unit})
}
fn queue(id: &str, code: &str) -> Value {
    json!({"id":id,"category":"building","kind":"produce","type":code})
}

#[test]
fn only_a_real_move_delays_yard_repositioning() {
    for (label, sent, waits) in [
        ("stance", "r:5:guard:car", false),
        ("stale alias", "r:4:march:car:16:8", false),
        ("unrelated drop", "r:5:superweapon:car:16:8", false),
        ("rejected", "", false),
        ("direct", "park", true),
        ("routed", "r:5:march:car:16:8", true),
        ("path", "r:5:march_path:car:16:8:15:9", true),
    ] {
        let mut v = view();
        advance(&mut v, 5);
        v["units"] = json!([actor("car", "AMCV", 17)]);
        v["units"][0]["capabilities"] = json!(["march", "guard"]);
        v["actions"] = json!([{"id":"park","unit":"car","kind":"move","x":16,"y":8}]);
        let mut bot = Bot::default();
        let commands: Vec<String> = (!sent.is_empty())
            .then(|| sent.to_owned())
            .into_iter()
            .collect();
        {
            let w = World::read(&v).unwrap();
            let ids = bot.registry.advance(&w, &bot.book);
            let intel = strategic::Intel::read(&w, &bot.book, bot.policy);
            let t = combat::Turn {
                w: &w,
                ids: &ids,
                book: &bot.book,
                map: &bot.map,
                intel: &intel,
                policy: bot.policy,
            };
            bot.construction
                .submitted(&t, &execute::dispatched(&t, &commands), &commands);
        }
        advance(&mut v, 6);
        v["units"][0]["id"] = json!("new");
        v["actions"][0]["unit"] = json!("new");
        v["actions"][0]["id"] = json!("retry");
        let response = bot.decide(&v).unwrap();
        assert_eq!(
            response.iter().any(|s| s == "retry"),
            !waits,
            "{label} {sent} {response:?}"
        );
        if waits {
            advance(&mut v, 11);
            assert_eq!(bot.decide(&v).unwrap(), ["retry"], "{label} after expiry");
        }
    }
}
#[test]
fn keep_engineer_off_the_turning_mcv_then_resume_exploration() {
    for bonus in [false, true] {
        let mut b = Bot::default();
        b.map.atlas.sites.push(("CAOILD".into(), Cell(23, 7)));
        let mut v = view();
        if bonus {
            v["buildings"] = json!([obj("base", "NACNST", 5)]);
        }
        let mut e = actor("eng", "SENGINEER", 10);
        e["category"] = json!("infantry");
        v["units"] = json!([e, actor("car", "AMCV", 12)]);
        v["actions"] = json!([deploy("build", "car")]);
        assert_eq!(b.decide(&v).unwrap(), ["build"], "bonus={bonus}");
        advance(&mut v, 4);
        v["buildings"]
            .as_array_mut()
            .unwrap()
            .push(obj("second", "GACNST", 11));
        v["units"] = json!([e]);
        v["actions"] = json!([]);
        let orders = b.decide(&v).unwrap();
        assert!(
            orders.iter().any(|a| a.contains(":march:eng:")),
            "{orders:?}"
        );
    }
}
#[test]
fn mixed_yards_deploy_independently_and_production_follows_candidates() {
    let mut b = Bot::default();
    let mut v = view();
    advance(&mut v, 230);
    v["units"] = json!([
        actor("foreign", "SMCV", 18),
        actor("bonus", "PCV", 25),
        actor("m", "CMIN", 15)
    ]);
    v["buildings"] = json!([
        obj("a", "GACNST", 8),
        obj("power", "GAPOWR", 4),
        obj("ref", "GAREFN", 12),
        obj("b", "GAPILE", 5),
        obj("w", "GAWEAP", 9)
    ]);
    v["actions"] = json!([deploy("first", "foreign"), deploy("second", "bonus")]);
    let orders = b.decide(&v).unwrap();
    assert!(orders.contains(&"first".to_owned()) && orders.contains(&"second".to_owned()));
    advance(&mut v, 231);
    v["units"] = json!([
        actor("rekey", "SMCV", 18),
        actor("pcv", "PCV", 25),
        actor("m", "CMIN", 15)
    ]);
    v["actions"] = json!([deploy("again", "rekey"), deploy("again2", "pcv")]);
    assert!(!b.decide(&v).unwrap().iter().any(|s| s.starts_with("again")));
    advance(&mut v, 232);
    v["units"] = json!([actor("m", "CMIN", 15)]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"s","type":"NACNST","x":17,"y":6}));
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"y","type":"YACNST","x":24,"y":6}));
    v["actions"] = json!([queue("hand", "NAHAND"), queue("repeat", "GAPILE")]);
    assert!(b.decide(&v).unwrap().contains(&"hand".into()));
    advance(&mut v, 233);
    v["production"] =
        json!([{"category":"building","type":"NAHAND","progress":4,"state":"building"}]);
    v["actions"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 252);
    v["production"] =
        json!([{"category":"building","type":"NAHAND","progress":100,"state":"ready"}]);
    v["actions"] =
        json!([{"id":"place","kind":"place","type":"NAHAND","category":"building","x":13,"y":7}]);
    assert!(b.decide(&v).unwrap().contains(&"place".into()));
    advance(&mut v, 253);
    v["production"] = json!([]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(obj("b2", "NAHAND", 13));
    v["actions"] = json!([queue("factory", "NAWEAP")]);
    assert!(b.decide(&v).unwrap().contains(&"factory".into()));
}

#[test]
fn no_repeated_deploy_after_turning_or_budget_rejection() {
    let mut b = Bot::default();
    let mut v = view();
    v["units"] = json!([actor("car", "PCV", 20), actor("near", "LTNK", 24)]);
    v["actions"] = json!([deploy("ok", "car")]);
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    v["maxOrdersPerStep"] = json!(8);
    advance(&mut v, 1);
    assert_eq!(b.decide(&v).unwrap(), ["ok"]);
    advance(&mut v, 2);
    v["actions"] = json!([{"id":"stray","kind":"move","unit":"car","x":19,"y":7}]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 5);
    v["actions"] = json!([deploy("retry", "car")]);
    assert!(b.decide(&v).unwrap().contains(&"retry".into()));
}

#[test]
fn blocked_foundation_clears_the_escort_not_the_mcv() {
    let mut b = Bot::default();
    let mut v = view();
    v["units"] = json!([actor("car", "AMCV", 10), actor("escort", "MTNK", 12)]);
    v["actions"] = json!([{"id":"park","kind":"move","unit":"car","x":6,"y":7},
        {"id":"near","kind":"move","unit":"escort","x":11,"y":7},
        {"id":"free","kind":"move","unit":"escort","x":14,"y":7}]);
    assert_eq!(b.decide(&v).unwrap(), ["free"]);
    assert_eq!(crate::construction::origin(Cell(10, 7), (4, 4)), Cell(9, 6));
    assert_eq!(
        crate::construction::origin(Cell(10, 7), (2, 2)),
        Cell(10, 7)
    );
}

#[test]
fn yard_and_crate_tags_follow_rules_override() {
    let b = compile(
        "[General]\nBaseUnit=APOC,DRON\n[APOC]\nDeploysInto=BASE\n[DRON]\nDeploysInto=PLANT\n[BASE]\nConstructionYard=yes\n[OverlayTypes]\n0=CACHE\n1=CRATE\n[CACHE]\nCrate=yes\nLand=Water\n[CRATE]\nCrate=no",
    );
    assert_eq!(b.yard_for("APOC"), Some("BASE"));
    assert_eq!(b.yard_for("DRON"), None);
    assert_eq!(b.yard_for("AMCV"), None);
    assert_eq!(b.water_crate("CACHE"), Some(true));
    assert_eq!(b.water_crate("CRATE"), None);
}

fn crate_view() -> Value {
    let mut v = view();
    v["units"] = json!([actor("u", "MTNK", 12), actor("m", "HARV", 14)]);
    v["buildings"] = json!([obj("b", "GACNST", 6)]);
    v["terrain"] = json!([{"x":15,"y":7,"kind":0,"overlay":"CRATE"}]);
    v["actions"] = json!([{"id":"pick","unit":"u","kind":"move","x":15,"y":7},
        {"id":"miner","unit":"m","kind":"move","x":15,"y":7}]);
    v
}
#[test]
fn only_confirmed_orders_reserve_the_picker_and_the_box() {
    let mut b = Bot::default();
    let mut v = crate_view();
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["maxOrdersPerStep"] = json!(4);
    assert_eq!(b.decide(&v).unwrap(), ["pick"]);
    advance(&mut v, 2);
    assert!(!b.decide(&v).unwrap().contains(&"pick".into()));
    advance(&mut v, 3);
    v["terrain"][0]["overlay"] = json!("CRAT01");
    assert!(!b.decide(&v).unwrap().contains(&"pick".into()));
    advance(&mut v, 4);
    v["terrain"][0]["overlay"] = json!("CRATE");
    assert!(b.decide(&v).unwrap().contains(&"pick".into()));
}
#[test]
fn dont_divert_for_unseen_wrong_layer_or_covered_box() {
    for overlay in ["", "WCRATE", "CRAT01", "CRATE"] {
        let mut b = Bot::default();
        let mut v = crate_view();
        v["terrain"][0]["overlay"] = json!(overlay);
        if overlay == "CRATE" {
            v["enemies"] = json!([actor("e", "MTNK", 15)]);
        }
        let orders = b.decide(&v).unwrap();
        assert!(!orders.contains(&"pick".into()) && !orders.contains(&"miner".into()));
    }
}
#[test]
fn low_balance_critical_wrench_precedes_new_spending() {
    let mut v = view();
    v["buildings"] = json!([{"id":"factory","type":"NAWEAP","x":10,"y":7,"health":75}]);
    v["economy"]["credits"] = json!(31);
    v["maxOrdersPerStep"] = json!(1);
    v["actions"] = json!([{"id":"fix","kind":"repair","unit":"factory"},queue("power","NAPOWR")]);
    assert_eq!(Bot::default().decide(&v).unwrap(), ["fix"]);
    v["economy"]["credits"] = json!(0);
    assert!(!Bot::default().decide(&v).unwrap().contains(&"fix".into()));
}
