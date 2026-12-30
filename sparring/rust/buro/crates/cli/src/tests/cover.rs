use super::*;
use crate::rules::tests::compile;
fn book(change: &str) -> rules::Book {
    compile(&format!(
        "[CombatDamage]\nOccupyDamageMultiplier=1.2\nOccupyROFMultiplier=1.2\nOccupyWeaponRange=5\nBunkerDamageMultiplier=1.3\nBunkerROFMultiplier=1.3\nBunkerWeaponRangeBonus=2\n[APOC]\nTurret=yes\n[BuildingTypes]\n3=NATBNK\n4=NABNKR\n[NATBNK]\nStrength=1000\nArmor=steel\nBunker=yes\n[NABNKR]\nStrength=600\nCanBeOccupied=yes\nCanOccupyFire=yes\nMaxNumberOccupants=5\n[InfantryTypes]\n3=E2\n[E2]\nOccupier=yes\nStrength=100\nOccupyWeapon=UC\n[UC]\nROF=20\nDamage=20\nRange=6\n[HARV]\nPrimary=Gun\nStrength=1000\n{change}"
    ))
}
fn scenario(tank: bool) -> Value {
    let mut v = view();
    v["exploredTerrain"] = json!([{"x":2,"y":7,"cells":"ggggggggggggggg"}]);
    v["enemies"] = json!([obj("e", "HARV", 10)]);
    v["buildings"] = if tank {
        json!([{"id":"post","x":5,"y":7,"type":"NATBNK","category":"building","health":100}])
    } else {
        json!([{"id":"post","x":5,"y":7,"type":"NABNKR","category":"building","health":100,"capacity":5,"occupants":0}])
    };
    v["units"] = if tank {
        json!([{"id":"car","x":4,"y":7,"type":"APOC","category":"vehicle","health":55,"veterancy":3,"capabilities":["enter"]}])
    } else {
        json!([{"id":"rookie","x":4,"y":7,"type":"E2","category":"infantry","health":100,"capabilities":["garrison"]}])
    };
    v
}
#[test]
fn overlapping_tank_waits_while_a_different_vehicle_can_still_enter() {
    for (width, x, y, occupied) in [
        (2, 6, 7, true),
        (2, 5, 8, true),
        (2, 6, 8, true),
        (2, 7, 8, false),
        (1, 6, 7, false),
    ] {
        let rules = crate::rules::tests::compile_art(
            "[APOC]\nTurret=yes\n[BuildingTypes]\n3=NATBNK\n[NATBNK]\nStrength=1000\nArmor=steel\nBunker=yes\n[HARV]\nPrimary=Gun\nStrength=1000",
            &format!("[NATBNK]\nFoundation={width}x2"),
        );
        let mut b = Bot {
            book: rules,
            ..Default::default()
        };
        let mut v = scenario(true);
        v["units"][0]["x"] = json!(x);
        v["units"][0]["y"] = json!(y);
        v["units"].as_array_mut().unwrap().push(json!({"id":"other","x":3,"y":7,"type":"APOC","category":"vehicle","health":55,"capabilities":["enter"]}));
        b.decide(&v).unwrap();
        advance(&mut v, 12);
        let selected = b.decide(&v).unwrap();
        let expected = if occupied {
            "r:12:enter:other:post"
        } else {
            "r:12:enter:car:post"
        };
        assert_eq!(selected, [expected], "{width} {x} {y}");
        assert_eq!(b.skills.cover.shelters, 0);
    }
}

#[test]
fn delayed_tank_request_rechecks_the_applicant_and_recovers() {
    let mut b = Bot {
        book: book(""),
        ..Default::default()
    };
    let mut v = scenario(true);
    b.decide(&v).unwrap();
    advance(&mut v, 12);
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 13);
    v["maxOrdersPerStep"] = json!(1);
    v["units"][0]["x"] = json!(5);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 14);
    v["units"][0]["x"] = json!(4);
    assert_eq!(b.decide(&v).unwrap(), ["r:14:enter:car:post"]);
    assert_eq!(b.skills.cover.shelters, 0);
}

#[test]
fn headcount_accelerates_one_crew_clock() {
    let b = book("");
    let at = |c| b.get(c, "", 0, None);
    let fort = at("NABNKR");
    let u = at("E2");
    for (count, cooldown) in [(1, 16), (2, 8), (3, 4), (4, 4), (5, 3)] {
        let post = b.shelter.manned(fort, u, count);
        assert_eq!(
            (post.primary.base, post.primary.reload, post.primary.range),
            (24, cooldown, 1280),
            "count={count}"
        );
    }
    assert_eq!(b.shelter.manned(fort, u, 6).primary.base, 0);
    let tank = b.shelter.manned(at("NATBNK"), at("APOC"), 1);
    assert_eq!(
        (tank.primary.base, tank.primary.range, tank.primary.reload),
        (65, 2048, 30)
    );
    assert_eq!(
        b.shelter.manned(at("NATBNK"), at("APOC"), 2).primary.base,
        0
    );
}
#[test]
fn entry_loss_of_actor_and_building_ejection_are_distinct_steps() {
    let mut b = Bot {
        book: book(""),
        ..Default::default()
    };
    let mut v = scenario(true);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 12);
    assert_eq!(b.decide(&v).unwrap(), ["r:12:enter:car:post"]);
    assert_eq!(b.skills.cover.shelters, 0);
    advance(&mut v, 13);
    v["units"] = json!([]);
    v["buildings"][0]["id"] = json!("renamed");
    v["actions"] = json!([{"id":"eject","kind":"unload","unit":"renamed"}]);
    assert!(b.decide(&v).unwrap().is_empty());
    assert_eq!(b.skills.cover.shelters, 1);
    advance(&mut v, 14);
    v["enemies"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 24);
    assert_eq!(b.decide(&v).unwrap(), ["eject"]);
    assert_eq!(b.skills.cover.returns, 0);
    advance(&mut v, 25);
    v["units"] = scenario(true)["units"].clone();
    v["units"][0]["id"] = json!("new");
    v["actions"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    assert_eq!(b.skills.cover.returns, 1);
}
#[test]
fn imminent_destruction_releases_before_quiet_timeout() {
    let mut b = Bot {
        book: book(""),
        ..Default::default()
    };
    let mut v = scenario(true);
    b.decide(&v).unwrap();
    advance(&mut v, 12);
    b.decide(&v).unwrap();
    advance(&mut v, 13);
    v["units"] = json!([]);
    v["buildings"][0]["health"] = json!(30);
    v["actions"] = json!([{"id":"escape","kind":"unload","unit":"post"}]);
    assert_eq!(b.decide(&v).unwrap(), ["escape"]);
}
#[test]
fn denied_garrison_retries_observed_count_then_no_forced_evacuation() {
    let mut b = Bot {
        book: book(""),
        ..Default::default()
    };
    let mut v = scenario(false);
    v["maxOrdersPerStep"] = json!(0);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["maxOrdersPerStep"] = json!(1);
    v["units"][0]["id"] = json!("other");
    assert_eq!(b.decide(&v).unwrap(), ["r:1:garrison:other:post"]);
    advance(&mut v, 2);
    v["units"] = json!([]);
    v["buildings"][0]["occupants"] = json!(1);
    assert!(b.decide(&v).unwrap().is_empty());
    assert_eq!(b.skills.cover.shelters, 1);
    advance(&mut v, 22);
    v["enemies"] = json!([]);
    assert!(b.decide(&v).unwrap().is_empty());
    assert_eq!(b.skills.cover.returns, 0);
}
#[test]
fn wrong_crew_damaged_full_unseen_and_config_disabled_are_rejected() {
    for (i, patch) in [
        "",
        "",
        "",
        "[E2]\nOccupier=no",
        "[NABNKR]\nCanBeOccupied=no",
        "",
    ]
    .iter()
    .enumerate()
    {
        let mut b = Bot {
            book: book(patch),
            ..Default::default()
        };
        let mut v = scenario(false);
        match i {
            0 => v["buildings"][0]["occupants"] = json!(5),
            1 => v["buildings"][0]["health"] = json!(25),
            2 => v["exploredTerrain"] = json!([]),
            5 => v["units"][0]["type"] = json!("I"),
            _ => {}
        }
        assert!(b.decide(&v).unwrap().is_empty(), "{i}");
    }
}

#[test]
fn controlled_foot_can_have_capability_but_not_entry() {
    let mut b = Bot {
        book: book(""),
        ..Default::default()
    };
    let mut v = scenario(false);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(obj("control", "YURI", 6));
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 1);
    v["units"].as_array_mut().unwrap().pop();
    assert!(b.decide(&v).unwrap().is_empty());
}

#[test]
fn a_rivals_bunker_is_read_as_full_and_other_buildings_stay_as_they_are() {
    let b = book("[E2]\nCost=100");
    let site = b.get("NABNKR", "building", 0, None);
    assert_eq!(crate::strategic::threat(site), 0, "no gun of its own");
    let full = crate::strategic::garrisoned(&b, site);
    assert!(crate::strategic::threat(full) > 0);
    assert_eq!(full.full, site.full, "the walls are the same");
    let soldier = b.get("E2", "infantry", 0, None);
    let one = b.shelter.manned(site, soldier, 1);
    assert!(full.primary.reload < one.primary.reload, "five of them");
    // A tank bunker takes one tank, which nobody can guess from outside.
    let tank = b.get("NATBNK", "building", 0, None);
    assert_eq!(
        crate::strategic::threat(crate::strategic::garrisoned(&b, tank)),
        crate::strategic::threat(tank)
    );
    // A house that nobody may enter never shoots.
    let b = book("[E2]\nCost=100\n[NABNKR]\nCanBeOccupied=no");
    let site = b.get("NABNKR", "building", 0, None);
    assert_eq!(
        crate::strategic::threat(crate::strategic::garrisoned(&b, site)),
        0
    );
}
