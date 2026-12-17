use super::*;
use crate::{
    memory::{Knowledge, Memory, Strategy},
    rules::{Book, tests::compile},
    strategic::Intel,
};

fn observe(
    m: &mut Memory,
    b: &Book,
    v: &Value,
    g: &mut geography::Geography,
    policy: options::Policy,
) -> Knowledge {
    let w = World::read(v).unwrap();
    g.update(&w);
    let mut i = Intel::read(&w, b, policy);
    m.observe(&w, g, b, &mut i, policy);
    i.knowledge
}
fn asset(id: &str, code: &str, x: i32) -> Value {
    let mut v = obj(id, code, x);
    v["category"] = json!("building");
    v["owner"] = json!("alpha");
    v
}
fn mobile(id: &str, code: &str, x: i32) -> Value {
    let mut v = obj(id, code, x);
    v["category"] = json!("vehicle");
    v["health"] = json!(100);
    v["owner"] = json!("alpha");
    v
}
#[test]
fn stale_buildings_are_memory_only_and_sampled_empty_or_new_owner_retires() {
    let mut v = view();
    let mut m = Memory::default();
    let mut g = geography::Geography::default();
    let b = compile("[BASE]\nCost=1500");
    v["enemies"] = json!([asset("a", "BASE", 18)]);
    let visit = |m: &mut Memory, g: &mut geography::Geography, v: &Value| {
        observe(m, &b, v, g, Default::default())
    };
    let fresh = visit(&mut m, &mut g, &v);
    assert_eq!(fresh.primary().unwrap().assets, 1500);
    advance(&mut v, 2);
    v["enemies"] = json!([]);
    let old = visit(&mut m, &mut g, &v);
    assert_eq!(old.stale_goal, Some(Cell(18, 7)));
    assert!(old.primary().unwrap().hidden > 0);
    advance(&mut v, 3);
    v["enemies"] = json!([asset("different", "BASE", 18)]);
    let back = visit(&mut m, &mut g, &v);
    assert_eq!((back.regained, back.contacts.len()), (1, 1));
    advance(&mut v, 4);
    v["enemies"] = json!([]);
    v["terrain"] = json!([{"x":18,"y":7,"kind":0}]);
    let cleared = visit(&mut m, &mut g, &v);
    assert!(cleared.contacts.is_empty());
    assert_eq!(cleared.verified_empty, 1);
    advance(&mut v, 5);
    v["enemies"] = json!([asset("b", "BASE", 18)]);
    visit(&mut m, &mut g, &v);
    advance(&mut v, 6);
    v["enemies"] = json!([]);
    v["buildings"] = json!([asset("our", "BASE", 18)]);
    assert!(visit(&mut m, &mut g, &v).contacts.is_empty());
}
#[test]
fn mobile_tracks_ignore_recycled_aliases_and_drop_stale_or_ambiguous_heading() {
    let mut v = view();
    let mut m = Memory::default();
    let mut g = geography::Geography::default();
    let b = compile("[APOC]\nSpeed=10");
    v["enemies"] = json!([mobile("a", "APOC", 18), mobile("b", "APOC", 20)]);
    observe(&mut m, &b, &v, &mut g, Default::default());
    advance(&mut v, 1);
    v["enemies"] = json!([mobile("b", "APOC", 19)]);
    let state = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(state.contacts.len(), 1);
    assert!(state.contacts[0].previous.is_none());
    advance(&mut v, 2);
    v["enemies"] = json!([mobile("r", "APOC", 18)]);
    assert_eq!(
        observe(&mut m, &b, &v, &mut g, Default::default()).contacts[0].heading(),
        Cell(-1, 0)
    );
    advance(&mut v, 80);
    v["enemies"] = json!([]);
    assert!(
        observe(&mut m, &b, &v, &mut g, Default::default())
            .contacts
            .is_empty()
    );
}
#[test]
fn economic_signal_and_strategy_are_per_owner_and_switch_on_new_evidence() {
    let mut v = view();
    let mut m = Memory::default();
    let mut g = geography::Geography::default();
    let b = compile(
        "[BuildingTypes]\n3=NAWEAP\n4=GATECH\n5=NAMISL\n[NAWEAP]\nFactory=UnitType\nCost=2000\n[GATECH]\nCost=2000\n[VehicleTypes]\n4=HTNK\n[HTNK]\nStrength=400\nCost=900\nSpeed=6\nPrimary=Gun\n[HARV]\nHarvester=yes\nCost=1400\nStrength=500\nStorage=40\nSpeed=4\n[General]\nPrerequisiteTech=GATECH\nBuildSpeed=.8\nMultipleFactory=.8\n[BASE]\nProduceCashAmount=20\nProduceCashDelay=100\n[NAMISL]\nSuperWeapon=NukeSpecial",
    );
    v["enemies"] = json!([
        asset("f", "NAWEAP", 23),
        asset("g", "NAWEAP", 24),
        asset("oil", "BASE", 26),
        mobile("m", "HARV", 29),
        asset("l", "GATECH", 45)
    ]);
    v["enemies"][4]["owner"] = json!("beta");
    let a = observe(&mut m, &b, &v, &mut g, Default::default());
    let one = &a.enemies["alpha"];
    assert_eq!(
        (one.strategy, one.factories, one.workers),
        (Strategy::MassArmor, 2, 1)
    );
    assert!(one.income900 > 180);
    // C=900 at speed .8 yields 648 frames. Two factories give floor(518 / 54) * 54 = 486.
    assert_eq!(one.production900, 900 * 900 / 486);
    assert_eq!(a.enemies["beta"].strategy, Strategy::Technology);
    advance(&mut v, 60);
    v["enemies"] = json!([]);
    let b1 = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(b1.enemies["alpha"].plausible_reserve, 1666 * 960 / 900);
    v["enemySuperweaponTimers"] =
        json!([{"type":"NukeSpecial","player":"beta","displaySecondsRemaining":20}]);
    advance(&mut v, 61);
    let c = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(c.enemies["beta"].strategy, Strategy::Superweapon);
    v["players"] = json!([{"name":"alpha","defeated":true}]);
    advance(&mut v, 62);
    assert!(
        !observe(&mut m, &b, &v, &mut g, Default::default())
            .enemies
            .contains_key("alpha")
    );
}

#[test]
fn bayesian_intel_populates_24_hypotheses_and_respects_ablation() {
    let mut v = view();
    let mut m = Memory::default();
    let mut g = geography::Geography::default();
    let b = compile(
        "[BuildingTypes]\n3=NAWEAP\n4=GATECH\n[NAWEAP]\nFactory=UnitType\nCost=2000\n[GATECH]\nCost=2000\n[VehicleTypes]\n4=HTNK\n[HTNK]\nStrength=400\nCost=900\nSpeed=6\nPrimary=Gun",
    );
    v["enemies"] = json!([asset("f", "NAWEAP", 23), asset("l", "GATECH", 24)]);
    let k = observe(&mut m, &b, &v, &mut g, Default::default());
    let alpha = &k.enemies["alpha"];
    assert_eq!(alpha.belief.hypotheses.len(), 24);
    assert_eq!(
        alpha
            .belief
            .hypotheses
            .iter()
            .map(|h| h.prob_bps)
            .sum::<u32>(),
        10_000
    );

    let ablated = options::Options::parse(["--ablate", "bayesian-intel"].map(Into::into))
        .unwrap()
        .policy;
    let k_off = observe(&mut m, &b, &v, &mut g, ablated);
    assert!(k_off.enemies["alpha"].belief.hypotheses.is_empty());
}

#[test]
fn diagonal_motion_does_not_create_a_chain_of_hidden_vehicles() {
    let b = compile("[APOC]\nSpeed=7\nCanDisguise=yes\nDisguiseWhenStill=yes");
    for modern in [true, false] {
        let policy = if modern {
            Default::default()
        } else {
            options::Options::parse(["--ablate", "association"].map(Into::into))
                .unwrap()
                .policy
        };
        let mut v = view();
        let mut g = geography::Geography::default();
        let mut m = Memory::default();
        for n in 0..14 {
            advance(&mut v, n);
            let mut u = mobile(&format!("e{n}"), "APOC", 21 + n as i32 * 2);
            u["y"] = json!(20 + n);
            v["enemies"] = json!([u]);
            let k = observe(&mut m, &b, &v, &mut g, policy);
            if modern {
                assert_eq!(k.contacts.len(), 1, "tick {n}");
                assert_eq!(k.hazards.len(), 1, "tick {n}");
                assert_eq!(k.contacts[0].trail.samples, n as u16 + 1);
                assert_eq!(k.contacts[0].trail.origin, Some(Cell(21, 20)));
                assert_eq!(k.primary().unwrap().hidden, 0);
            } else if n > 0 {
                assert!(k.contacts.len() > 1, "tick {n}");
            }
        }
    }
}

#[test]
fn anonymous_of_the_same_type_do_not_borrow_identity_when_columns_cross() {
    let mut v = view();
    let mut g = geography::Geography::default();
    let mut m = Memory::default();
    let b = compile("[APOC]\nSpeed=9");
    v["enemies"] = json!([mobile("first", "APOC", 15), mobile("other", "APOC", 21)]);
    observe(&mut m, &b, &v, &mut g, Default::default());
    advance(&mut v, 2);
    v["enemies"] = json!([mobile("other", "APOC", 18), mobile("first", "APOC", 18)]);
    let k = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!((k.contacts.len(), k.linked, k.ambiguous), (2, 0, 2));
    assert!(
        k.contacts
            .iter()
            .all(|c| c.previous.is_none() && c.first == 32)
    );
    assert_eq!(k.primary().unwrap().hidden, 0);
    advance(&mut v, 3);
    v["enemies"] = json!([mobile("e", "APOC", 42)]);
    let k = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(k.contacts.len(), 3);
    assert!(k.contacts[0].previous.is_none());
}

#[test]
fn reappearance_across_a_gap_counts_assets_once_but_does_not_assert_heading() {
    let mut v = view();
    let mut g = geography::Geography::default();
    let mut m = Memory::default();
    let b = compile("[APOC]\nSpeed=7");
    v["enemies"] = json!([mobile("a", "APOC", 10)]);
    observe(&mut m, &b, &v, &mut g, Default::default());
    advance(&mut v, 1);
    v["enemies"] = json!([]);
    observe(&mut m, &b, &v, &mut g, Default::default());
    advance(&mut v, 2);
    v["enemies"] = json!([mobile("b", "APOC", 13)]);
    let k = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(
        (k.contacts.len(), k.regained, k.contacts[0].first),
        (1, 1, 0)
    );
    assert_eq!(k.contacts[0].trail.gap, 32);
    assert!(k.contacts[0].previous.is_none());
    advance(&mut v, 3);
    v["enemies"][0]["owner"] = json!("beta");
    let k = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(k.enemies.len(), 2);
    assert!(k.contacts[0].previous.is_none());
}
fn mirage() -> Book {
    compile(
        "[General]\nDefaultMirageDisguises=TREE01,TREE02\n[APOC]\nDisguiseWhenStill=yes\nCanDisguise=yes\nSpeed=5\n[Gun]\nRange=7\n[Elite]\nRange=9",
    )
}
#[test]
fn a_tree_change_is_not_an_enemy_or_permission_and_a_contact_expires() {
    let b = mirage();
    let mut v = view();
    let mut g = geography::Geography::default();
    let mut m = Memory::default();
    g.atlas.furniture = Some([(Cell(9, 7), "TREE01".to_owned())].into());
    v["terrain"] =
        json!([{"kind":0,"x":9,"y":7,"object":"TREE01"},{"kind":0,"x":10,"y":7,"object":"TREE02"}]);
    let state = observe(&mut m, &b, &v, &mut g, Default::default());
    assert_eq!(state.suspicious, [Cell(10, 7)]);
    assert!(state.contacts.is_empty() && state.hazards.is_empty());
    advance(&mut v, 1);
    v["enemies"] = json!([mobile("a", "APOC", 15)]);
    let seen = observe(&mut m, &b, &v, &mut g, Default::default());
    assert!(seen.hazards[0].visible);
    advance(&mut v, 2);
    v["enemies"] = json!([]);
    let memory = observe(&mut m, &b, &v, &mut g, Default::default());
    assert!(!memory.hazards[0].visible);
    assert_eq!(memory.hazards[0].reach, 10);
    assert!(memory.avoid(Cell(2, 7), Cell(38, 7)));
    assert!(!memory.avoid(Cell(13, 7), Cell(2, 7)));
    advance(&mut v, 30);
    assert!(
        observe(&mut m, &b, &v, &mut g, Default::default())
            .hazards
            .is_empty()
    );
}

#[test]
fn no_infantry_probes_and_no_ground_fire_on_friendly_or_neutral() {
    let mut b = Bot {
        book: mirage(),
        ..Default::default()
    };
    let mut v = view();
    v["enemies"] = json!([mobile("mirage", "APOC", 10)]);
    v["units"] = json!([obj("soldier", "I", 3), mobile("vehicle", "APOC", 7)]);
    v["units"][0]["category"] = json!("infantry");
    v["units"][0]["capabilities"] = json!(["march"]);
    v["terrain"] = json!([{"kind":0,"x":10,"y":7}]);
    b.decide(&v).unwrap();
    advance(&mut v, 1);
    v["enemies"] = json!([]);
    v["neutralBuildings"] = json!([asset("oil", "BASE", 10)]);
    v["actions"] = json!([{"id":"cell","kind":"force_attack","unit":"vehicle","x":10,"y":7}]);
    assert!(!b.decide(&v).unwrap().contains(&"cell".into()));
    v["neutralBuildings"] = json!([]);
    advance(&mut v, 2);
    assert_eq!(b.decide(&v).unwrap(), ["cell"]);
    advance(&mut v, 3);
    assert!(b.decide(&v).unwrap().is_empty());
    advance(&mut v, 6);
    v["units"][0]["type"] = json!("DOG");
    v["exploredTerrain"] = json!([{"x":2,"y":7,"cells":"ggggggggggg"}]);
    b.map.atlas.opposite = Some(Cell(24, 7));
    let commands = b.decide(&v).unwrap();
    assert!(
        commands.iter().all(|s| !s.contains(":soldier:")),
        "{commands:?}"
    );
}
#[test]
fn protect_each_capturable_site_and_only_spyable_sites_from_spies() {
    for (code, agent, enabled) in [
        ("GACNST", false, true),
        ("GAWEAP", false, true),
        ("CAOILD", false, true),
        ("CAAIRP", false, true),
        ("CATHOSP", false, true),
        ("GAREFN", true, true),
        ("CAOILD", true, false),
        ("GAPOWR", false, false),
    ] {
        let cfg = format!(
            "[BuildingTypes]\n9={code}\n[{code}]\nCapturable={}\nSpyable={}\nCost=1800\n[I]\nEngineer={}\nAgent={}\nInfiltrate={}\nSpeed=4\nStrength=80\n[APOC]\nSpeed=8",
            if !agent && enabled { "yes" } else { "no" },
            if agent && enabled { "yes" } else { "no" },
            if agent { "no" } else { "yes" },
            if agent { "yes" } else { "no" },
            if agent { "yes" } else { "no" }
        );
        let book = compile(&cfg);
        let mut v = view();
        v["buildings"] = json!([asset("yard", "BASE", 1), asset("asset", code, 50)]);
        v["units"] = json!([mobile("defender", "APOC", 49)]);
        v["enemies"] = json!([obj("intruder", "I", 53)]);
        v["enemies"][0]["category"] = json!("infantry");
        v["actions"] =
            json!([{"id":"defend","kind":"attack","unit":"defender","target":"intruder"}]);
        let w = World::read(&v).unwrap();
        let intel = strategic::Intel::read(&w, &book, Default::default());
        let track = tracking::Registry::default().advance(&w, &book);
        let map = geography::Geography::default();
        let turn = combat::Turn {
            w: &w,
            book: &book,
            ids: &track,
            intel: &intel,
            map: &map,
            policy: Default::default(),
        };
        let mut watch = watch::Watch::default();
        let mut tasks = combat::Activity::default();
        let mut out = vec![];
        watch.plan(&turn, &mut tasks, &mut out);
        assert_eq!(
            !execute::resolve(&w, out).is_empty(),
            enabled,
            "{code}, agent={agent}"
        );
        assert_eq!(tasks.verified, 0);
    }
}

#[test]
fn crew_mine_host_income_follows_rules_not_the_yarefn_name() {
    let mut v = view();
    v["enemies"] = json!([asset("h", "HOSTX", 22), asset("y", "YAREFN", 24)]);
    let rules = compile(
        "[BuildingTypes]\n3=HOSTX\n4=YAREFN\n\
         [HOSTX]\nEnslaves=SLAVE\nSlavesNumber=4\nSlaveReloadRate=24\n\
         [YAREFN]\nPower=-30\n\
         [InfantryTypes]\n3=SLAVE\n[SLAVE]\nSlaved=yes\nStorage=3\nSpeed=4\nHarvestRate=150",
    );
    let mut m = Memory::default();
    let mut g = geography::Geography::default();
    let k = observe(&mut m, &rules, &v, &mut g, Default::default());
    let e = &k.enemies["alpha"];
    assert_eq!((e.workers, e.income900), (1, 25 * 18));
    let plain = compile("[BuildingTypes]\n4=YAREFN\n[YAREFN]\nPower=-30");
    let mut m = Memory::default();
    let k = observe(&mut m, &plain, &v, &mut g, Default::default());
    let e = &k.enemies["alpha"];
    assert_eq!((e.workers, e.income900), (0, 0));
}
