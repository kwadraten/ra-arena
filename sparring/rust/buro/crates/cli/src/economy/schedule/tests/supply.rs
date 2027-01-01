use super::*;

fn catalogue() -> Book {
    let mut b = crate::rules::tests::compile(
        "[BuildingTypes]\n1=HQ\n2=PLANT\n3=POST\n4=RADAR\n5=FIELD\n6=WORKS\n\
        [HQ]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n\
        [PLANT]\nCost=600\nPower=150\nStrength=500\n\
        [POST]\nCost=1000\nPower=-50\nPrimary=GUN\nPowered=yes\nStrength=800\n\
        [FIELD]\nCost=500\nPower=-50\nPrimary=GUN\nPowered=no\nStrength=800\n\
        [GUN]\nDamage=25\nRange=6\nROF=15\n\
        [RADAR]\nRadar=yes\nCost=1000\nPower=-50\nStrength=1000\n\
        [WORKS]\nFactory=UnitType\nCost=2000\nPower=-25\nStrength=1000\n\
        [VehicleTypes]\n1=TANK\n[TANK]\nCost=600\nStrength=200\nSpeed=6\n",
    );
    b.build_speed = 700;
    b.multi = 800;
    b
}

fn view() -> Value {
    let (_, mut v) = input(2100);
    v["units"] = json!([]);
    v["buildings"] = json!([
        {"id":"h","type":"HQ","x":5,"y":5,"health":100},
        {"id":"p","type":"PLANT","x":4,"y":1,"health":100},
        {"id":"g","type":"POST","x":9,"y":6,"health":100},
        {"id":"f","type":"WORKS","x":2,"y":10,"health":100}
    ]);
    v["actions"] = json!([
        {"id":"r","kind":"produce","category":"building","type":"RADAR"},
        {"id":"m","kind":"produce","category":"vehicle","type":"TANK"},
        {"id":"p","kind":"produce","category":"building","type":"PLANT"}
    ]);
    v["economy"]["powerOutput"] = json!(150);
    v["economy"]["powerDrain"] = json!(110);
    v
}

fn orders(b: &Book, v: &Value) -> Vec<String> {
    let mut result = vec![];
    at(b, v, false, |t| {
        let mut t = Turn { ..*t };
        t.policy.mode = crate::options::MatchMode::Megawealth;
        result = select(
            &t,
            &Production::default(),
            0,
            &[(234, "RADAR"), (220, "TANK")],
        )
        .1;
    });
    result.sort();
    result
}

#[test]
fn a_ten_point_shortfall_must_not_switch_off_the_only_gun() {
    let b = catalogue();
    assert!(b.facts("POST").is_powered_defense);
    let mut v = view();
    assert_eq!(orders(&b, &v), ["PLANT", "TANK"]);
    v["economy"]["credits"] = json!(1500);
    assert_eq!(orders(&b, &v), ["TANK"]);
    v["economy"]["credits"] = json!(2100);
    v["actions"].as_array_mut().unwrap().pop();
    assert_eq!(orders(&b, &v), ["TANK"]);
    v["economy"]["powerDrain"] = json!(100);
    assert_eq!(orders(&b, &v), ["RADAR", "TANK"]);
}

#[test]
fn a_ready_gun_reserves_its_drain_but_an_independent_post_does_not() {
    let b = catalogue();
    let mut v = view();
    v["buildings"][2]["type"] = json!("FIELD");
    assert_eq!(orders(&b, &v), ["RADAR", "TANK"]);
    v["economy"]["powerDrain"] = json!(60);
    for state in ["ready", "building", "paused"] {
        v["production"] =
            json!([{"category":"defense","state":state,"type":"POST","progress":100}]);
        assert_eq!(orders(&b, &v), ["PLANT", "TANK"], "{state}");
    }
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn stock_gatling_gun_needs_power_before_radar() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        return;
    };
    let b = Book::load(
        &crate::rules::Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(b.facts("YAGGUN").is_powered_defense);
    at(&b, &view(), false, |t| {
        assert!(grid::disconnects(t, Some(40), "NAPSIS"))
    });
}
