use super::*;
use crate::{combat::*, rules::tests::compile, strategic::Intel};
fn duel(change: &str) -> (Vec<String>, Report) {
    let mut v = view();
    v["units"] = json!([obj("u", "APOC", 5)]);
    v["enemies"] = json!([obj("t", "HARV", 8)]);
    v["actions"] = json!([{"kind":"attack","unit":"u","target":"t","id":"shoot"},{"kind":"move","unit":"u","id":"kite","x":1,"y":7}]);
    let config = format!(
        "[APOC]\nOpportunityFire=yes\nSpeed=10\nStrength=200\nCost=800\n[Gun]\nROF=180\n[HARV]\nArmor=heavy\nStrength=200\nCost=800\nPrimary=Reply\n[Reply]\nDamage=12\nROF=50\nRange=3\n{change}"
    );
    let book = compile(&config);
    let w = World::read(&v).unwrap();
    let map = geography::Geography::default();
    let ids = tracking::Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        map: &map,
        book: &book,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    let mut out = vec![];
    let mut c = Combat::default();
    let mut a = Activity::default();
    let mut r = c.plan(&t, &mut a, &mut out);
    let orders = execute::resolve(&w, out);
    c.submitted(&t, &orders, &mut r);
    (orders, r)
}
#[test]
fn static_switch_reaches_real_candidate_not_just_profile() {
    for (s, expected) in [
        ("", "kite"),
        ("[APOC]\nMobileFire=no", "shoot"),
        ("[Gun]\nFireWhileMoving=no", "shoot"),
        ("[APOC]\nOpportunityFire=no", "shoot"),
        ("[APOC]\nCanPassiveAquire=no", "shoot"),
    ] {
        let (orders, r) = duel(s);
        assert!(r.nodes > 0 && r.nodes <= 192);
        assert_eq!(orders, [expected], "{s} {:?}", r.actions);
        assert_eq!(r.actions.len(), 1);
    }
}
#[test]
fn building_value_follows_power_margin_owner_and_blast() {
    let mut v = view();
    v["enemies"] = json!([
        obj("p", "PLANT", 12),
        obj("q", "BASE", 13),
        obj("c", "BASE", 14)
    ]);
    for e in v["enemies"].as_array_mut().unwrap() {
        e["category"] = json!("building");
        e["owner"] = json!("one");
    }
    let b = compile("[BASE]\nPowered=yes\nPower=-35\nCost=1000\nStrength=100");
    let first = |v: &Value| {
        let w = World::read(v).unwrap();
        let i = Intel::read(&w, &b, Default::default());
        let t = i.by_id("p").unwrap();
        (t.value, t.would_cut_power, t.chain)
    };
    let (base, trigger, chain) = first(&v);
    assert!(trigger);
    assert!(chain > 0);
    v["enemies"][1]["owner"] = json!("two");
    v["enemies"][2]["owner"] = json!("two");
    let (other, trigger, _) = first(&v);
    assert!(!trigger && base > other);
    v["buildings"] = json!([obj("friend", "BASE", 11)]);
    assert!(first(&v).2 < chain);
    v["enemies"][1]["owner"] = json!("one");
    v["enemies"][0]["health"] = json!(25);
    assert!(!first(&v).1);
}
#[test]
fn missing_records_or_tied_motion_do_not_reuse_identity() {
    let mut reg = tracking::Registry::default();
    let mut v = view();
    let book = rules::Book::default();
    v["units"] = json!([obj("a", "HTNK", 7), obj("b", "HTNK", 9)]);
    let w = World::read(&v).unwrap();
    let before = reg.advance(&w, &book);
    let first = before.id(w.units[0]);
    let second = before.id(w.units[1]);
    advance(&mut v, 1);
    v["units"] = json!([obj("a", "HTNK", 8)]);
    let w = World::read(&v).unwrap();
    let f = reg.advance(&w, &book);
    assert!(f.get(first).is_none() && f.get(second).is_none());
    let fresh = f.id(w.units[0]);
    advance(&mut v, 2);
    v["units"][0]["id"] = json!("new");
    let w = World::read(&v).unwrap();
    assert_eq!(reg.advance(&w, &book).get(fresh).unwrap().id, "new");
    advance(&mut v, 60);
    let w = World::read(&v).unwrap();
    assert!(reg.advance(&w, &book).get(fresh).is_none());
}
#[test]
fn explicit_terrain_is_bound_and_rejects_overlaps() {
    let hash = "c".repeat(64);
    let atlas = json!({"schema":1,"source":hash,"rules":hash,"starts":{"0":[64,55],"1":[56,82]},"tech":[],"regions":[],
 "size":"0,0,70,60","local":"2,7,66,47"});
    let mut m = geography::Geography::default();
    m.atlas = atlas::Atlas::parse(&atlas, &format!("{hash}-{hash}")).unwrap();
    assert!(!m.atlas.inside(Cell(0, 0)));
    assert!(m.atlas.inside(Cell(56, 82)));
    let mut rows = json!({"schema":1,"source":hash,"rules":hash,"theater":"ARID","rows":[[70,40,20,3,0],[71,40,20,4,0]]});
    m.import(&rows).unwrap();
    assert!(m.walk(Cell(41, 70)));
    assert!(!m.walk(Cell(41, 71)));
    rows["rows"][1] = json!([70, 44, 1, 1, 0]);
    assert!(m.import(&rows).is_err());
    rows["source"] = json!("changed");
    rows["rows"] = json!([[70, 40, 1, 1, 1]]);
    assert!(m.import(&rows).is_err());
}
#[test]
fn drop_rejects_a_public_rally_outside_this_map() {
    let mut v = view();
    let mut b = Bot::default();
    let h = "1".repeat(64);
    b.map.atlas=atlas::Atlas::parse(&json!({"schema":1,"source":h,"rules":h,"starts":{"0":[56,81],"1":[82,54]},"regions":[],"tech":[],"size":"0,0,70,60","local":"2,7,66,47"}),&format!("{h}-{h}")).unwrap();
    v["units"] = json!([{"id":"u","type":"SMCV","x":56,"y":81}]);
    v["rally"] = json!([93, 106]);
    v["superweapons"] = json!([{"type":"ParaDropSpecial","target":"cell"}]);
    let orders = b.decide(&v).unwrap();
    assert_eq!(orders, ["r:0:superweapon:ParaDropSpecial:69:67"]);
}
#[test]
fn no_blind_entry_when_the_depot_may_be_busy() {
    let mut v = view();
    let mut b = Bot {
        book: compile("[HARV]\nStorage=40\n[NAREFN]\nPower=-40\n[BuildingTypes]\n3=NAREFN"),
        ..Default::default()
    };
    v["units"] = json!([{"id":"m","type":"HARV","x":3,"y":7,"cargo":36,"capabilities":["enter"]},obj("other","HARV",19)]);
    v["buildings"] = json!([{"id":"r","type":"NAREFN","category":"building","x":15,"y":7}]);
    b.decide(&v).unwrap();
    advance(&mut v, 14);
    assert!(b.decide(&v).unwrap().is_empty());
}
