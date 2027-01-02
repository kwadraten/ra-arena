use super::*;
use crate::options::Entry;
fn building(id: &str, code: &str, x: i32) -> Value {
    json!({"id":id,"type":code,"category":"building","x":x,"y":7,"health":100})
}
fn opening() -> (Bot, Value) {
    let mut bot = Bot::default();
    bot.policy.entry = Entry::Relay;
    bot.map.atlas.starts = vec![Cell(5, 7), Cell(36, 7)];
    let mut v = view();
    advance(&mut v, 59);
    v["buildings"] = json!([
        building("home", "NACNST", 5),
        building("train", "NAHAND", 8)
    ]);
    v["units"] = json!([{"id":"e","type":"SENGINEER","category":"infantry","x":10,"y":7,"health":100,"capabilities":["march"]}]);
    v["enemies"] = json!([building("b", "GAPILE", 33), building("cy", "GACNST", 36)]);
    v["actions"] = json!([{"id":"base","kind":"capture","unit":"e","target":"cy"},
        {"id":"take","kind":"capture","unit":"e","target":"b"}]);
    (bot, v)
}
fn secured(v: &mut Value) {
    advance(v, 60);
    v["units"] = json!([]);
    v["enemies"] = json!([building("cy", "GACNST", 36)]);
    v["actions"] =
        json!([{"id":"runner","kind":"produce","type":"SENGINEER","category":"infantry"}]);
    let mut b = building("front", "GAPILE", 33);
    b["capabilities"] = json!(["primary_factory"]);
    v["buildings"].as_array_mut().unwrap().push(b);
}
#[test]
fn plot_first_runner_compares_the_walk_to_both_doors() {
    for (case, yard, barracks, order) in [
        ("at yard", 14, 33, "base"),
        ("shorter walk", 21, 33, "base"),
        ("similar walks", 31, 33, "take"),
        ("near post", 36, 16, "take"),
    ] {
        let (mut bot, mut v) = opening();
        v["enemies"][0]["x"] = barracks.into();
        v["enemies"][1]["x"] = yard.into();
        assert_eq!(
            bot.decide(&v).unwrap(),
            [order],
            "{case}: {yard} {barracks}"
        );
    }
}

#[test]
fn choose_barracks_then_change_producer_before_local_capture() {
    let (mut bot, mut v) = opening();
    assert_eq!(bot.decide(&v).unwrap(), ["take"]);
    secured(&mut v);
    let orders = bot.decide(&v).unwrap();
    assert_eq!(orders, ["r:60:primary_factory:front", "runner"]);
    advance(&mut v, 61);
    v["buildings"][2]["id"] = json!("rekey");
    v["production"] =
        json!([{"category":"infantry","state":"building","type":"SENGINEER","progress":98}]);
    assert_eq!(
        bot.decide(&v).unwrap(),
        Vec::<String>::new(),
        "tick 61 duplicate or repeated primary order"
    );
    advance(&mut v, 62);
    v["production"] = json!([]);
    v["units"] = json!([obj("second", "SENGINEER", 34)]);
    v["actions"] = json!([{"id":"next","kind":"capture","unit":"second","target":"cy"}]);
    assert!(bot.decide(&v).unwrap().contains(&"next".into()));
    advance(&mut v, 63);
    v["buildings"].as_array_mut().unwrap().remove(2);
    v["buildings"][1]["capabilities"] = json!(["primary_factory"]);
    v["units"] = json!([]);
    v["actions"] = json!([]);
    assert_eq!(bot.decide(&v).unwrap(), ["r:63:primary_factory:train"]);
}
#[test]
fn primary_rejected_by_budget_can_retry_but_no_capability_cannot() {
    let (mut bot, mut v) = opening();
    bot.decide(&v).unwrap();
    secured(&mut v);
    v["maxOrdersPerStep"] = json!(0);
    assert!(bot.decide(&v).unwrap().is_empty());
    advance(&mut v, 61);
    v["maxOrdersPerStep"] = json!(1);
    v["buildings"][2]["id"] = json!("fresh");
    assert_eq!(bot.decide(&v).unwrap(), ["r:61:primary_factory:fresh"]);
    advance(&mut v, 74);
    v["buildings"][2]["capabilities"] = json!([]);
    assert_eq!(bot.decide(&v).unwrap(), ["runner"]);
}
#[test]
fn cannot_change_an_enemy_producer_or_a_walking_unit() {
    let (_, mut v) = opening();
    v["units"][0]["capabilities"] = json!(["primary_factory"]);
    v["enemies"][0]["capabilities"] = json!(["primary_factory"]);
    let w = World::read(&v).unwrap();
    for u in [w.units[0], w.targets["b"], w.bases[0]] {
        assert!(
            execute::resolve(&w, vec![(1, execute::Intent::Stance(u, "primary_factory"))])
                .is_empty()
        );
    }
}
#[test]
fn walking_control_keeps_the_old_target_and_never_toggles_a_home_barracks() {
    let (mut bot, mut v) = opening();
    bot.policy.entry = Entry::Direct;
    assert_eq!(bot.decide(&v).unwrap(), ["base"]);
    secured(&mut v);
    assert!(
        !bot.decide(&v)
            .unwrap()
            .iter()
            .any(|cmd| cmd.contains(":primary_factory:"))
    );
}
const CARRIER: &str = r#"
[General]
BuildSpeed=.7
[InfantryTypes]
5=SENGINEER
6=E1
7=GGI
8=DOG
[VehicleTypes]
9=HTK
[BuildingTypes]
3=NAHAND
4=NACNST
5=GAPILE
6=GACNST
7=GAPOWR
8=NAWEAP
[SENGINEER]
Size=1
Engineer=yes
Speed=4
Strength=100
Cost=500
[HTK]
Speed=8
Passengers=5
SizeLimit=2
Crusher=yes
Cost=500
Strength=180
[GGI]
Crushable=yes
DeployedCrushable=no
[E1]
Crushable=yes
[NAHAND]
Factory=InfantryType
[NACNST]
Factory=BuildingType
[GAPILE]
Factory=InfantryType
Capturable=yes
Cost=500
[GACNST]
ConstructionYard=yes
Capturable=yes
[GAPOWR]
Power=200
[NAWEAP]
Factory=UnitType
"#;
fn convoy(end: i32, change: &str) -> (Bot, Value) {
    let (mut bot, mut v) = opening();
    bot.policy.entry = Entry::Adaptive;
    bot.book = rules::tests::compile(&format!("{CARRIER}\n{change}"));
    v["units"][0]["x"] = json!(11);
    v["units"].as_array_mut().unwrap().push(
        json!({"id":"car","type":"HTK","category":"vehicle","x":12,"y":7,
        "capabilities":["march","move_target","stop"],"health":100}),
    );
    v["enemies"] = json!([building("b", "GAPILE", end)]);
    v["actions"] = json!([{"id":"load","kind":"board","unit":"e","target":"car"},
        {"id":"take","kind":"capture","unit":"e","target":"b"}]);
    v["exploredTerrain"] = json!(
        (0..19)
            .map(|y| json!({"x":0,"y":y,"cells":"g".repeat(80)}))
            .collect::<Vec<_>>()
    );
    (bot, v)
}
#[test]
fn adaptive_compares_complete_transfer_with_walking() {
    for (d, change, order) in [
        (39, "", "load"),
        (17, "", "take"),
        (39, "[HTK]\nSpeed=4", "take"),
        (39, "[SENGINEER]\nSpeed=8", "take"),
        (39, "[HTK]\nPassengers=0", "take"),
    ] {
        let (mut b, v) = convoy(d, change);
        assert!(
            b.decide(&v).unwrap().contains(&order.to_owned()),
            "{d} {change} {order}"
        );
    }
}
#[test]
fn carrying_a_passenger_prioritizes_blockers_but_never_assumes_deployment() {
    for (code, change, cross) in [
        ("E1", "", true),
        ("GGI", "", false),
        ("E1", "[HTK]\nCrusher=no", false),
        ("E1", "[E1]\nExplodes=yes", false),
    ] {
        let (mut b, mut v) = convoy(39, change);
        assert!(b.decide(&v).unwrap().contains(&"load".to_owned()));
        advance(&mut v, 60);
        v["units"].as_array_mut().unwrap().remove(0);
        v["units"][0]["id"] = json!("newCar");
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"category":"infantry","type":code,
        "id":"block","x":14,"y":7,"health":100}));
        v["actions"] = json!([{"id":"drop","kind":"unload","unit":"newCar"}]);
        let issued = b.decide(&v).unwrap();
        assert_eq!(
            issued.iter().any(|x| x == "r:60:move_target:newCar:block"),
            cross,
            "{code} {change} {issued:?}"
        );
        assert!(!issued.contains(&"drop".to_owned()));
    }
}
#[test]
fn no_assumed_passenger_if_the_boarding_order_lost_arbitration() {
    let (mut b, mut v) = convoy(39, "");
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 60);
    v["maxOrdersPerStep"] = json!(4);
    v["units"].as_array_mut().unwrap().remove(0);
    v["actions"] = json!([{"id":"drop","kind":"unload","unit":"car"}]);
    let orders = b.decide(&v).unwrap();
    assert!(
        !orders
            .iter()
            .any(|x| x == "drop" || x.contains(":march:car:39"))
    );
}
#[test]
fn a_lost_forward_barracks_does_not_cancel_an_accepted_capture() {
    let (mut bot, mut v) = opening();
    bot.decide(&v).unwrap();
    secured(&mut v);
    bot.decide(&v).unwrap();
    advance(&mut v, 61);
    v["units"] = json!([obj("second", "SENGINEER", 34)]);
    v["actions"] = json!([{"unit":"second","kind":"capture","id":"next","target":"cy"}]);
    assert!(bot.decide(&v).unwrap().contains(&"next".to_owned()));
    advance(&mut v, 62);
    v["buildings"].as_array_mut().unwrap().remove(2);
    v["neutralBuildings"] = json!([building("oil", "CAOILD", 35)]);
    v["actions"] = json!([{"unit":"second","kind":"capture","id":"again","target":"cy"},
        {"unit":"second","kind":"capture","id":"divert","target":"oil"}]);
    let orders = bot.decide(&v).unwrap();
    assert!(
        !orders
            .iter()
            .any(|s| matches!(s.as_str(), "again" | "divert"))
    );
}

#[test]
fn capture_keeps_a_moving_courier_under_the_same_assignment_and_retries_a_stall() {
    let (mut bot, mut v) = opening();
    assert_eq!(bot.decide(&v).unwrap(), ["take"]);
    for i in 60..=75 {
        advance(&mut v, i);
        v["units"][0]["x"] = (10 + (i - 59) / 2).into();
        v["actions"][1]["id"] = format!("take_{i}").into();
        let orders = bot.decide(&v).unwrap();
        assert!(orders.is_empty(), "{i} {orders:?}");
    }
    let mut retried = vec![];
    for i in 76..=87 {
        advance(&mut v, i);
        v["actions"][1]["id"] = format!("new_{i}").into();
        let orders = bot.decide(&v).unwrap();
        if !orders.is_empty() {
            assert_eq!(orders, [format!("new_{i}")]);
            retried.push(i);
        }
    }
    assert_eq!(retried.len(), 1);
    assert!(retried[0] >= 81, "a single slow step is not a stuck unit");
}

#[test]
fn a_recorded_match_gives_the_same_orders_as_an_unrecorded_one() {
    let path = std::env::temp_dir().join(format!("buro-ledger-{}", std::process::id()));
    let play = |record: bool| {
        let (mut bot, mut v) = opening();
        if record {
            bot.policy.record_economy = true;
            bot.diagnostics = Some(std::fs::File::create(&path).unwrap());
        }
        let mut sent = vec![bot.decide(&v).unwrap()];
        secured(&mut v);
        sent.push(bot.decide(&v).unwrap());
        for i in 61..70 {
            advance(&mut v, i);
            v["units"] = json!([obj("second", "SENGINEER", 26 + (i - 61) as i32)]);
            v["units"][0]["category"] = json!("infantry");
            v["units"][0]["capabilities"] = json!(["march"]);
            v["actions"] = json!([{"id":format!("go{i}"),"kind":"capture","unit":"second","target":"cy"},
                {"id":format!("more{i}"),"kind":"produce","type":"SENGINEER","category":"infantry"}]);
            sent.push(bot.decide(&v).unwrap());
        }
        sent
    };
    let plain = play(false);
    assert_eq!(plain, play(true));
    assert!(plain.iter().filter(|orders| !orders.is_empty()).count() > 3);
    let log = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    // Each order in the log has the name of the module that asked for it.
    let mut signed = 0;
    for (line, orders) in log.lines().zip(&plain) {
        let row = serde_json::from_str::<Value>(line).unwrap();
        let table = row["proposals"].as_object().unwrap();
        let sent = table.values().map(|n| n[0].as_u64().unwrap()).sum::<u64>();
        assert_eq!(sent as usize, orders.len(), "{table:?} {orders:?}");
        signed += sent;
    }
    assert!(signed > 3);
}
