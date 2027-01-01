//! Purchases after infiltration need a current offer, a matching field
//! controller and enough cash to keep the other commitments.
use super::*;

fn roster() -> rules::Book {
    rules::tests::compile(
        "[General]\nBuildSpeed=.6\n\
         [InfantryTypes]\n3=CCOMAND\n4=CIVAN\n5=PTROOP\n\
         [CCOMAND]\nRequiresStolenAlliedTech=yes\nSpeed=5\nCost=1800\nStrength=120\nArmor=none\nPrimary=Rifle\nSecondary=Satchel\n\
         [Rifle]\nDamage=80\nRange=6\nROF=12\nWarhead=Soft\n\
         [Soft]\nVerses=100%,100%,100%,0%,0%,0%,0%,0%,0%,0%,0%\n\
         [Satchel]\nDamage=900\nROF=20\nRange=2\nWarhead=Site\n\
         [Site]\nVerses=0%,0%,0%,0%,0%,0%,100%,100%,100%,0%,0%\n\
         [CIVAN]\nRequiresStolenSovietTech=yes\nSpeed=5\nCost=1600\nArmor=none\nStrength=100\nPrimary=Fuse\n\
         [Fuse]\nDamage=3000\nROF=10\nRange=2\nWarhead=Timed\n\
         [Timed]\nIvanBomb=yes\n\
         [PTROOP]\nRequiresStolenThirdTech=yes\nSpeed=5\nArmor=none\nCost=1100\nStrength=100\nPrimary=Mind\nC4=yes\n\
         [Mind]\nRange=7\nROF=80\n\
         [APOC]\nSpeed=5\n\
         [BASE]\nCost=2400\nStrength=750\n\
         [BuildingTypes]\n20=NACNST\n21=NAREFN\n22=NAWEAP\n23=NAHAND\n\
         [NACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n\
         [NAREFN]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nStrength=800\n\
         [NAWEAP]\nFactory=UnitType\nStrength=800\n\
         [NAHAND]\nFactory=InfantryType\nStrength=500",
    )
}

fn world_for(code: &str) -> Value {
    let mut v = scenario(code, "infantry");
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(obj("camp", "NAHAND", 14));
    v["enemies"] = json!([enemy("BASE", "building", 32)]);
    v
}

fn orders(
    book: &rules::Book,
    v: &Value,
    off: &str,
    market: &investment::Investment,
) -> Vec<String> {
    let policy = if off.is_empty() {
        Default::default()
    } else {
        options::Options::parse(["--ablate", off].map(std::ffi::OsString::from))
            .unwrap()
            .policy
    };
    let w = world::World::read(v).unwrap();
    let mut registry = tracking::Registry::default();
    let t = combat::Turn {
        w: &w,
        map: &geography::Geography::default(),
        book,
        intel: &strategic::Intel::read(&w, book, policy),
        ids: &registry.advance(&w, book),
        policy,
    };
    let mut prod = production::Production::default();
    prod.observe(&t);
    let mut out = Vec::new();
    economy::plan(
        &t,
        market,
        &prod,
        Default::default(),
        &Default::default(),
        &mut Default::default(),
        &mut out,
    );
    execute::resolve(&w, out)
}

#[test]
fn commando_competes_only_with_a_current_offer_and_a_real_damage_channel() {
    let b = roster();
    let m = investment::Investment::default();
    let mut v = world_for("CCOMAND");
    let on = review(&b, &v, "CCOMAND");
    assert_eq!((on.reason, on.admitted), ("exchange", true));
    assert_eq!(orders(&b, &v, "", &m), ["buy"]);
    for off in ["economy", "exchange", "procurement"] {
        assert!(orders(&b, &v, off, &m).is_empty(), "{off}");
    }
    v["actions"] = json!([]);
    assert!(orders(&b, &v, "", &m).is_empty());
    advance(&mut v, 427);
    v["actions"] = json!([{"id":"now","kind":"produce","type":"CCOMAND","category":"infantry"}]);
    v["enemies"] = json!([]);
    assert!(orders(&b, &v, "", &m).is_empty());
    v["enemies"] = json!([enemy("BASE", "building", 32)]);
    assert_eq!(orders(&b, &v, "", &m), ["now"]);
    v["actions"][0]["category"] = json!("vehicle");
    assert!(orders(&b, &v, "", &m).is_empty());
    let timed = world_for("CIVAN");
    let fuse = review(&b, &timed, "CIVAN");
    assert_eq!((fuse.reason, fuse.admitted), ("no_opportunity", false));
    assert!(orders(&b, &timed, "", &m).is_empty());
}

#[test]
fn a_new_recruit_must_leave_the_reserve_and_the_existing_orders_intact() {
    let b = roster();
    let mut m = investment::Investment::default();
    let mut v = world_for("CCOMAND");
    v["economy"]["credits"] = json!(2999);
    assert!(orders(&b, &v, "", &m).is_empty());
    v["economy"]["credits"] = json!(3000);
    assert_eq!(orders(&b, &v, "", &m), ["buy"]);
    v["economy"]["credits"] = json!(4000);
    v["production"] =
        json!([{"type":"APOC","category":"vehicle","state":"building","progress":0,"queued":0}]);
    assert!(orders(&b, &v, "", &m).is_empty());
    v["production"] =
        json!([{"type":"CCOMAND","category":"infantry","state":"paused","progress":30,"queued":0}]);
    assert!(orders(&b, &v, "", &m).is_empty());
    v["production"][0]["state"] = json!("building");
    assert!(orders(&b, &v, "", &m).is_empty());
    v["production"] = json!([]);
    m.selling = true;
    assert!(orders(&b, &v, "", &m).is_empty());
    m.selling = false;
    m.imminent = true;
    assert!(orders(&b, &v, "", &m).is_empty());
    m.imminent = false;
    assert_eq!(orders(&b, &v, "", &m), ["buy"]);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(obj("vet", "CCOMAND", 12));
    assert!(orders(&b, &v, "", &m).is_empty());
}

#[test]
fn psychic_recruit_needs_an_active_controller_and_a_free_victim() {
    let b = roster();
    let m = investment::Investment::default();
    let mut v = world_for("PTROOP");
    v["enemies"] = json!([enemy("APOC", "vehicle", 28)]);
    assert_eq!(orders(&b, &v, "", &m), ["buy"]);
    assert!(orders(&b, &v, "mind", &m).is_empty());
    v["units"][2] = obj("control", "YURI", 11);
    assert!(orders(&b, &v, "", &m).is_empty());
    v["units"].as_array_mut().unwrap().truncate(2);
    assert_eq!(orders(&b, &v, "", &m), ["buy"]);
}
