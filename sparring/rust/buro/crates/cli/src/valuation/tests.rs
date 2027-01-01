use super::*;

fn book() -> crate::rules::Book {
    crate::rules::tests::compile(
        r#"
[VehicleTypes]
4=HEAVY
5=CHEAP
6=AAONLY
[HEAVY]
Armor=heavy
Strength=400
Cost=900
Primary=Gun
[CHEAP]
Armor=heavy
Strength=400
Cost=300
Primary=Gun
[AAONLY]
Armor=heavy
Strength=400
Cost=500
Primary=Flak
"#,
    )
}

#[test]
fn value_follows_capability_not_price() {
    let b = book();
    let heavy = b.get("HEAVY", "vehicle", 0, None);
    let cheap = b.get("CHEAP", "vehicle", 0, None);
    assert!(heavy.body_known && heavy.cost_known);
    assert_eq!(price(heavy), 900);
    assert_eq!(price(cheap), 300);
    assert_eq!(intrinsic(heavy), intrinsic(cheap));
    assert!(ground_dps(heavy) > 0);
    assert_eq!(strength(heavy, 50), intrinsic(heavy) as i32 / 2);
}

#[test]
fn anti_air_is_profiled_separately_from_ground_fire() {
    let b = book();
    let apoc = b.get("APOC", "vehicle", 0, None);
    let aa = b.get("AAONLY", "vehicle", 0, None);
    let gun = b.get("HEAVY", "vehicle", 0, None);
    assert!(ground_dps(apoc) > 0 && air_dps(apoc) > 0);
    assert_eq!(ground_dps(aa), 0);
    assert!(air_dps(aa) > 0);
    assert!(range_cells(aa, true) >= 7);
    assert_eq!(air_dps(gun), 0);
    assert!(anti_air(aa).0 > 0);
}

#[test]
fn line_role_comes_from_stats_not_a_name_list() {
    let b = book();
    assert!(line(b.get("HEAVY", "vehicle", 0, None), "vehicle"));
    assert!(line(b.get("APOC", "vehicle", 0, None), "vehicle"));
    assert!(!line(b.get("I", "infantry", 0, None), "infantry"));
    assert!(!line(b.get("BASE", "building", 0, None), "building"));
    assert!(!line(b.get("A", "aircraft", 0, None), "aircraft"));
}
