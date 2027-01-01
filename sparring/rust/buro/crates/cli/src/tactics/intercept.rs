use super::*;
use crate::{
    geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
    tracking::Registry,
};
use serde_json::json;

fn observe(
    tactics: &mut Tactics,
    step: u32,
    x: Option<i32>,
    immune: bool,
    ablate: bool,
    held: bool,
) -> Vec<String> {
    check(tactics, step, x, immune, ablate, held).0
}

fn check(
    tactics: &mut Tactics,
    step: u32,
    x: Option<i32>,
    immune: bool,
    ablate: bool,
    held: bool,
) -> (Vec<String>, Option<bool>) {
    let book = compile(&format!(
        "[VehicleTypes]\n1=DRON\n2=HARV\n[DRON]\nCost=500\nSpeed=10\nArmor=light\nStrength=100\nPrimary=Jump\nImmuneToRadiation={}\n\
        [Jump]\nDamage=50\nROF=60\nRange=1.8\nWarhead=Para\n[Para]\nParasite=yes\n\
        [HARV]\nWeeder=no\nHarvester=yes\nCost=1400\nStrength=1000\nArmor=medium\nSpeed=5\n\
        [InfantryTypes]\n1=DESO\n[DESO]\nCost=600\nStrength=150\nArmor=plate\nSpeed=4\nDeployer=yes\nDeployFire=yes\nSecondary=Field\n\
        [Field]\nDamage=1\nROF=60\nRange=1\nRadLevel=500\nWarhead=Rad\n[Rad]\nCellSpread=10\nRadiation=yes\n\
        [BuildingTypes]\n1=NAHAND\n[NAHAND]\nFactory=InfantryType\nStrength=500\nArmor=steel",
        if immune { "yes" } else { "no" }
    ));
    let mut targets = vec![
        json!({"id":"m","owner":"red","type":"HARV","category":"vehicle","x":35,"y":20,"health":100}),
    ];
    let mut actions = vec![json!({"id":"raid","kind":"attack","unit":"d","target":"m"})];
    if let Some(x) = x {
        targets.push(json!({"id":"r","owner":"red","category":"infantry","type":"DESO","x":x,"y":20,"health":100}));
        actions.push(json!({"id":"intercept","kind":"attack","unit":"d","target":"r"}));
    }
    let v = json!({"tick":step,"frame":step*16,"rally":[10,20],"maxOrdersPerStep":4,
       "units":[{"id":"d","type":"DRON","category":"vehicle","x":15,"y":20,"health":100}],
       "buildings":[{"id":"b","type":"NAHAND","category":"building","x":10,"y":20,"health":100}],
       "production":[],"enemies":targets,"terrain":[],"neutralBuildings":[],"actions":actions});
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let map = Geography::default();
    let args: &[&str] = if ablate {
        &["--ablate", "field-intercept"]
    } else {
        &[]
    };
    let policy = Options::parse(args.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        book: &book,
        policy,
        map: &map,
        ids: &ids,
        intel: &intel,
    };
    let mut a = Activity::default();
    if held {
        a.occupied.insert(ids.id(w.units[0]));
    }
    let mut output = vec![];
    let free = w
        .targets
        .get("r")
        .map(|&e| tactics.drone_free_for(&t, w.units[0], e));
    tactics.plan(&t, &mut a, &mut output);
    (crate::execute::resolve(&w, output), free)
}

#[test]
fn a_signed_drone_raid_is_not_local_cover_even_before_the_next_order_is_sent() {
    let mut t = Tactics::default();
    assert_eq!(observe(&mut t, 1, None, true, false, false), ["raid"]);
    let end = t.missions.values().next().unwrap().until;
    let (orders, free) = check(&mut t, 2, Some(14), true, false, false);
    assert_eq!(free, Some(false));
    assert_eq!(orders, ["raid"]);
    let expired = end.div_ceil(16);
    let (orders, free) = check(&mut t, expired, Some(14), true, false, false);
    assert_eq!(free, Some(true));
    assert_eq!(orders, ["intercept"]);
    assert_eq!(
        check(&mut t, expired + 1, Some(14), true, false, false).1,
        Some(true)
    );
}

#[test]
fn a_handoff_overrides_the_specialists_previous_intercept() {
    let mut t = Tactics::default();
    assert_eq!(
        observe(&mut t, 1, Some(14), true, false, false),
        ["intercept"]
    );
    let m = t.missions.values().next().unwrap();
    let actor = m.actor;
    let other = t.desk.borrow_mut().open();
    t.desk
        .borrow_mut()
        .hand_over(actor, m.task, other, m.until)
        .unwrap();
    let (orders, free) = check(&mut t, 2, Some(14), true, false, false);
    assert_eq!(free, Some(false));
    assert!(orders.is_empty());
    assert_eq!(t.desk.borrow().owner(actor), Some(other));
}

#[test]
fn an_available_immune_drone_can_answer_a_local_carrier_without_stealing_a_mission() {
    for (case, x, immune, off, action) in [
        ("near", 14, true, false, "intercept"),
        ("at response radius", 28, true, false, "intercept"),
        ("distant", 29, true, false, "raid"),
        ("vulnerable", 14, false, false, "raid"),
        ("ablation", 14, true, true, "raid"),
    ] {
        assert_eq!(
            observe(&mut Tactics::default(), 1, Some(x), immune, off, false),
            [action],
            "{case}"
        );
    }
    let mut t = Tactics::default();
    assert!(observe(&mut t, 1, Some(14), true, false, true).is_empty());
    assert_eq!(
        observe(&mut t, 2, Some(14), true, false, false),
        ["intercept"]
    );
    assert_eq!(
        observe(&mut t, 3, None, true, false, false),
        ["raid"],
        "release on lost contact"
    );
    assert_eq!(
        observe(&mut t, 4, Some(14), true, false, false),
        ["raid"],
        "a signed mission is not a spare drone"
    );
}
