use super::*;
use crate::{rules::tests::compile, strategic::Intel};

#[test]
fn quantized_points_count_duplicates_only_in_this_view() {
    let mut v = view();
    v["enemyProjectiles"] = json!([
 {"x":528,"y":512,"z":-16},{"x":528,"y":512,"z":-16},
 {"x":529,"y":512,"z":0},{"x":-16,"y":512,"z":0},{"x":131072,"y":512,"z":0},
 {"x":4096,"y":2048,"z":0},{"x":16,"y":32}]);
    let book = rules::Book::default();
    let sample = |v: &Value| {
        let w = World::read(v).unwrap();
        let intel = Intel::read(&w, &book, Default::default());
        (intel.projectiles.len(), intel.pressure(Cell(2, 3)))
    };
    assert_eq!(sample(&v), (3, 2));
    v["enemyProjectiles"] = Value::Null;
    assert_eq!(sample(&v), (0, 0));
}

#[test]
fn public_timer_is_owner_and_configuration_specific_and_does_not_authorize_actions() {
    let mut v = view();
    v["enemies"] =
        json!([{"id":"b","type":"BASE","x":12,"y":10,"category":"building","owner":"Alpha"}]);
    v["enemySuperweaponTimers"] =
        json!([{"player":"Bravo","type":"Storm","displaySecondsRemaining":0}]);
    let book = compile("[BASE]\nSuperWeapon2=Storm\nCost=1000");
    let read = |v: &Value| {
        let w = World::read(v).unwrap();
        let intel = Intel::read(&w, &book, Default::default());
        intel.by_id("b").unwrap().value
    };
    let base = read(&v);
    // BASE is a superweapon structure by rule fact (`SuperWeapon2=Storm`),
    // so it also carries the non-superweapons target bonus of 700.
    assert_eq!(base, 1000 + 700);
    v["enemySuperweaponTimers"][0]["player"] = json!("Alpha");
    assert_eq!(read(&v), base + 3000);
    v["enemySuperweaponTimers"][0]["displaySecondsRemaining"] = json!(61);
    assert_eq!(read(&v), base + 1475);
    v["enemySuperweaponTimers"][0]["type"] = json!("Storm2");
    assert_eq!(read(&v), base);
    v["enemySuperweaponTimers"][0]["type"] = json!("Storm");
    v["enemySuperweaponTimers"][0]["displaySecondsRemaining"] = json!(-1);
    assert_eq!(read(&v), base);
    v["enemySuperweaponTimers"][0]["displaySecondsRemaining"] = json!(0);
    let mut b = Bot {
        book,
        ..Bot::default()
    };
    assert!(b.decide(&v).unwrap().is_empty());
    v["enemies"] = json!([]);
    advance(&mut v, 1);
    assert!(b.decide(&v).unwrap().is_empty());
}
