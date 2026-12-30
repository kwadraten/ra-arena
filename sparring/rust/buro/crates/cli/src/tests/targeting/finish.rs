use super::*;

fn plant() -> (Bot, Value) {
    let book = rules::tests::compile(
        "[General]\nBaseUnit=AMCV,SMCV,PCV\n[BuildingTypes]\n5=POWER\n6=NACNST\n7=CAOILD\n\
        [VehicleTypes]\n6=SMCV\n[NACNST]\nStrength=900\nArmor=wood\nCost=3000\nConstructionYard=yes\n\
        [POWER]\nStrength=1000\nArmor=wood\nCost=1000\nExplodes=yes\nDeathWeapon=Flash\nPower=500\n\
        [CAOILD]\nInsignificant=yes\n[Flash]\nDamage=600\nRange=20\nWarhead=Cloud\nProjectile=P\n\
        [Cloud]\nCellSpread=10\nPercentAtMax=.4\nVerses=1,1,1,1,1,1,1,1,1,1,1\n\
        [SMCV]\nStrength=500\nCost=3000\nSpeed=6\n[APOC]\nSpeed=6\n[Gun]\nDamage=110\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
    );
    let mut v = scene(&["POWER"], 6);
    advance(&mut v, 500);
    v["rally"] = json!([3, 7]);
    v["allies"] = json!([]);
    v["players"] = json!([{"own":true,"name":"blue","defeated":false},{"own":false,"name":"red","defeated":false}]);
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["type"] = json!("APOC");
        u["y"] = json!(18 + i);
    }
    v["exploredTerrain"] = json!(
        (6..35)
            .map(|y| json!({"x":14,"y":y,"cells":"gggggggggggggggggggggggggggggggg"}))
            .collect::<Vec<_>>()
    );
    let mut bot = Bot {
        book,
        ..Default::default()
    };
    bot.policy.short_game = Some(true);
    (bot, v)
}

#[test]
fn a_last_explosive_plant_does_not_hold_a_victorious_column_forever() {
    let (mut bot, v) = plant();
    let w = world::World::read(&v).unwrap();
    let raw = strategic::Intel::read(&w, &bot.book, bot.policy)
        .by_id("e0")
        .unwrap();
    assert!(
        raw.chain < -raw.value,
        "blast must stop an ordinary salvo: {} {}",
        raw.chain,
        raw.value
    );
    let orders = bot.decide(&v).unwrap();
    assert!(
        orders.iter().any(|id| id.starts_with("hit")),
        "the verified final target must admit legal fire: {orders:?}"
    );
}

fn inspect(bot: &mut Bot, v: &Value) -> (i32, i32) {
    let w = world::World::read(v).unwrap();
    bot.map.update(&w);
    let mut i = strategic::Intel::read(&w, &bot.book, bot.policy);
    bot.memory
        .observe(&w, &bot.map, &bot.book, &mut i, bot.policy);
    let before = i.by_id("e0").unwrap();
    i.finish(&w, &bot.map, &bot.book, bot.policy);
    let first = i.by_id("e0").unwrap();
    i.finish(&w, &bot.map, &bot.book, bot.policy);
    let second = i.by_id("e0").unwrap();
    assert_eq!(
        second.chain, before.chain,
        "the blast cost still enters the combat model"
    );
    assert_eq!(
        second.value, first.value,
        "a second assessment must not pay twice"
    );
    (before.value + before.chain, second.value + second.chain)
}

#[test]
fn a_lone_sighting_requires_survivors_a_survey_and_a_short_duel() {
    for label in [
        "early",
        "long",
        "unspecified",
        "empty roster",
        "third seat",
        "wrong owner",
        "ally",
        "no sight",
        "no base",
        "own mcv",
        "own building",
        "wounded",
        "other yard",
        "other mcv",
        "disabled",
        "memory",
        "opponent",
        "ordinary",
        "insignificant",
    ] {
        let (mut bot, mut v) = plant();
        match label {
            "early" => advance(&mut v, 249),
            "long" => bot.policy.short_game = Some(false),
            "unspecified" => bot.policy.short_game = None,
            "empty roster" => v["players"] = json!([]),
            "third seat" => v["players"]
                .as_array_mut()
                .unwrap()
                .push(json!({"name":"gray","own":false})),
            "wrong owner" => v["players"][1]["name"] = json!("gray"),
            "ally" => v["allies"] = json!([{"x":26,"y":19}]),
            "no sight" => v["exploredTerrain"] = json!([]),
            "no base" => v["buildings"] = json!([]),
            "own mcv" => v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"relief","type":"SMCV","x":30,"y":17,"category":"vehicle"})),
            "own building" => v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"forward","type":"NACNST","x":30,"y":21,"category":"building"})),
            "wounded" => {
                for u in v["units"].as_array_mut().unwrap() {
                    u["health"] = json!(10);
                }
            }
            "other yard" | "other mcv" | "insignificant" => {
                let (code, category) = match label {
                    "other yard" => ("NACNST", "building"),
                    "other mcv" => ("SMCV", "vehicle"),
                    _ => ("CAOILD", "building"),
                };
                v["enemies"].as_array_mut().unwrap().push(
                    json!({"id":"e1","type":code,"x":41,"y":27,"owner":"red","category":category}),
                );
            }
            "disabled" | "memory" | "opponent" => {
                let name = if label == "disabled" {
                    "last-site"
                } else {
                    label
                };
                bot.policy.knobs = options::Options::parse(["--ablate".into(), name.into()])
                    .unwrap()
                    .policy
                    .knobs;
            }
            "ordinary" => {}
            _ => unreachable!(),
        }
        let (before, after) = inspect(&mut bot, &v);
        assert!(
            before < 0,
            "{label}: expected negative ordinary payoff, got {before}"
        );
        assert_eq!(
            after,
            if matches!(label, "ordinary" | "insignificant") {
                1000
            } else {
                before
            },
            "{label}"
        );
    }
}

#[test]
fn a_remembered_site_stays_a_veto_until_its_destruction_is_observed() {
    let (mut bot, mut v) = plant();
    v["enemies"].as_array_mut().unwrap().push(
        json!({"id":"other","owner":"red","type":"NACNST","x":58,"y":23,"category":"building"}),
    );
    assert!(inspect(&mut bot, &v).1 < 0);
    advance(&mut v, 501);
    v["enemies"].as_array_mut().unwrap().pop();
    assert!(inspect(&mut bot, &v).1 < 0, "hidden site");
    advance(&mut v, 502);
    v["terrain"] = json!([{"x":58,"y":23,"kind":0}]);
    v["exploredTerrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":58,"y":23,"cells":"g"}));
    assert_eq!(inspect(&mut bot, &v).1, 1000, "confirmed empty anchor");
    advance(&mut v, 519);
    v["exploredTerrain"] = json!([]);
    assert!(
        inspect(&mut bot, &v).1 < 0,
        "a stale ring cannot authorize a new volley"
    );
}
