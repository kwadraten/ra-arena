use super::*;
use crate::{
    combat::Turn, geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
    tracking::Registry, world::World,
};
use serde_json::{Value, json};

fn view() -> Value {
    json!({"tick":400,"frame":6400,"rally":[10,10],
           "buildings":[{"id":"tower","type":"POST","category":"building","x":10,"y":10,"health":100,"online":true}],
           "units":[{"id":"tank","type":"APOC","category":"vehicle","x":10,"y":12,"health":100}],
           "enemies":[{"id":"invader","type":"APOC","category":"vehicle","x":15,"y":10,"owner":"red","health":100}],
           "neutralBuildings":[],"terrain":[],"production":[],"actions":[],
           "economy":{"credits":100,"powerOutput":200,"powerDrain":60}})
}

fn inspect(v: &Value, flags: &[&str], test: impl FnOnce(&Turn)) {
    let book = compile(
        "[BuildingTypes]\n8=POST\n[POST]\nPrimary=Cannon\nArmor=steel\nStrength=600\nPower=-20\nPowered=yes\nCost=500\n[Cannon]\nDamage=100\nRange=6\nMinimumRange=2\nProjectile=P\nROF=30\nWarhead=WH\n[APOC]\nSpeed=8",
    );
    let w = World::read(v).unwrap();
    let map = Geography::default();
    let ids = Registry::default().advance(&w, &book);
    let policy = Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let intel = Intel::read(&w, &book, policy);
    test(&Turn {
        w: &w,
        book: &book,
        ids: &ids,
        intel: &intel,
        map: &map,
        policy,
    });
}

#[test]
fn only_a_live_post_facing_the_actual_raid_can_release_the_reserve() {
    let mut v = view();
    let check = |v: &Value, flags: &[&str], local: i32, strategic: i32| {
        inspect(v, flags, |t| {
            let mut posts = Force::default();
            posts.garrison(t, Some(&t.intel.targets));
            assert_eq!(posts.len(), local, "{v}");
            assert_eq!(
                i32::from(crate::shelters::reserve(t, t.w.bases[0]).is_some()),
                strategic,
                "{v}"
            );
            let mut whole = Force::default();
            whole.garrison(t, None);
            assert_eq!(whole.len(), strategic, "{v}");
        });
    };
    check(&v, &[], 1, 1);
    for x in [11, 17, 31] {
        v["enemies"][0]["x"] = json!(x);
        check(&v, &[], 0, 1);
        check(&v, &["--ablate", "post-cover"], 1, 1);
    }
    v["enemies"][0]["x"] = json!(15);
    for (key, value) in [
        ("online", json!(false)),
        ("underConstruction", json!(true)),
        ("health", json!(0)),
    ] {
        let clean = v["buildings"][0][key].clone();
        v["buildings"][0][key] = value;
        check(&v, &[], 0, 0);
        v["buildings"][0][key] = clean;
        check(&v, &[], 1, 1);
    }
    v["economy"]["powerOutput"] = json!(30);
    check(&v, &[], 0, 0);
    v["economy"]["powerOutput"] = json!(60);
    check(&v, &[], 1, 1);
}

#[test]
fn range_and_reload_overlap_without_inferring_hidden_timers() {
    let mut v = view();
    let observe = |v: &Value| {
        let mut delays = Vec::new();
        inspect(v, &[], |t| {
            let u = t.w.units[0];
            let s = t.book.profile(u);
            let e = &t.intel.targets[0];
            for x in [15, 17, 21, 42] {
                delays.push(opening(u, &s, std::iter::once((Cell(x, 12), &e.stats))));
            }
            assert_eq!(opening(u, &s, std::iter::empty()), 0);
        });
        delays
    };
    let ready = observe(&v);
    assert_eq!(ready[0], 0);
    assert!(ready[1] > 0 && ready[1] < ready[2] && ready[2] < OPENING_FRAMES);
    assert_eq!(ready[3], OPENING_FRAMES);
    v["units"][0]["weaponReady"] = json!(false);
    let late = observe(&v);
    assert_eq!(late[0], 20);
    assert_eq!(late[1], late[0].max(ready[1]));
    assert_eq!(late[2], ready[2]);
    v["units"][0]["weaponReady"] = json!(true);
    assert_eq!(observe(&v), ready);
}
