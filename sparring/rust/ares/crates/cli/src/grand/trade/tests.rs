use super::*;
use crate::{
    geography::Geography, options::Policy, rules::tests::compile, strategic::Intel,
    territory::Picture, tracking::Registry,
};
fn scene() -> Value {
    let mut v = json!({"frame":1600,"tick":100,"rally":[10,10],"units":[],"production":[],"terrain":[],"actions":[],
        "buildings":[{"id":"home","type":"NACNST","category":"building","x":10,"y":10,"health":100}],
        "enemies":[
            {"id":"hub","type":"GACNST","category":"building","owner":"red","x":54,"y":10,"health":100},
            {"id":"foe","type":"APOC","category":"vehicle","owner":"red","x":15,"y":10,"health":100}],
        "exploredTerrain":[],"neutralBuildings":[]});
    for i in 0..5 {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("u{i}"),"type":"APOC",
            "category":"vehicle","x":50,"y":9+i,"health":100,"capabilities":["march","attack_march"]}));
    }
    v
}
fn proposal(v: &Value, short: Option<bool>, rivals: usize, forgotten: bool) -> Proposal {
    let w = World::read(v).unwrap();
    let b = compile(
        "[General]\nBaseUnit=AMCV,SMCV,PCV\n[BuildingTypes]\n10=NACNST\n11=GACNST\n12=CAOILD\n[NACNST]\nConstructionYard=yes\nArmor=wood\nStrength=750\nCost=3000\n[GACNST]\nConstructionYard=yes\nArmor=wood\nStrength=750\nCost=3000\n[CAOILD]\nArmor=wood\nStrength=1000\nCost=1500\nInsignificant=yes\n[VehicleTypes]\n10=SMCV\n[SMCV]\nCost=3000\nArmor=heavy\nStrength=1000\nSpeed=5\n[APOC]\nSpeed=6\n[Gun]\nDamage=75\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
    );
    let ids = Registry::default().advance(&w, &b);
    let g = Geography::default();
    let policy = Policy {
        short_game: short,
        ..Default::default()
    };
    let mut intel = Intel::read(&w, &b, policy);
    intel.directive.position = std::rc::Rc::new(Picture {
        rivals,
        ..Default::default()
    });
    if forgotten {
        intel.knowledge.contacts.push(crate::memory::Contact {
            trail: Default::default(),
            owner: "red".into(),
            code: "GACNST".into(),
            cell: Cell(80, 40),
            previous: None,
            seen: 1488,
            first: 1248,
            fixed: true,
            quality: 70,
            health: 70,
            value: 2000,
            category: "building".into(),
        });
    }
    search(&Turn {
        w: &w,
        map: &g,
        book: &b,
        intel: &intel,
        ids: &ids,
        policy,
    })
}
#[test]
fn lead_can_race_then_must_revalidate_ownership_and_terminal_gates() {
    let mut v = scene();
    let a = proposal(&v, Some(true), 1, false);
    assert_eq!(a.choice, Choice::Race, "{a:?}");
    assert_eq!(a.force.len(), 5);
    assert_eq!(a.goal, Some(Cell(54, 10)));
    assert_eq!(proposal(&v, Some(true), 1, true).choice, Choice::Defend);
    assert_eq!(proposal(&v, Some(true), 2, false).choice, Choice::Defend);
    assert_eq!(proposal(&v, None, 1, false).choice, Choice::Defend);
    assert_eq!(proposal(&v, Some(false), 1, false).choice, Choice::Defend);
    let units = v["units"].clone();
    v["units"] = json!([]);
    assert!(!proposal(&v, Some(true), 1, false).active());
    v["units"] = units;
    v["enemies"][0]["owner"] = json!("green");
    assert_eq!(proposal(&v, Some(true), 1, false).choice, Choice::Defend);
}
#[test]
fn tech_capture_is_not_a_terminal_gate_but_mobile_base_is() {
    let mut v = scene();
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"extra","x":94,"y":40,"health":100,
        "category":"building","owner":"red","type":"CAOILD"}));
    assert!(proposal(&v, Some(true), 1, false).active());
    v["enemies"][2]["type"] = json!("SMCV");
    v["enemies"][2]["category"] = json!("vehicle");
    let blocked = proposal(&v, Some(true), 1, false);
    assert_eq!(blocked.balance.attack.clear, None);
    assert!(!blocked.active());
    v["enemies"].as_array_mut().unwrap().pop();
    assert!(proposal(&v, Some(true), 1, false).active());
}
