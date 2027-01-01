use super::*;
use crate::{atlas::Field, options::MatchMode, rules::tests::compile};
use serde_json::{Value, json};
fn view(frame: u32) -> Value {
    json!({"tick":frame/16,"frame":frame,"rally":[10,10],"units":[],"buildings":[],
        "enemies":[],"neutralBuildings":[],"actions":[],"production":[],"terrain":[],"exploredTerrain":[],
        "maxOrdersPerStep":64,"economy":{"credits":5000,"powerOutput":100,"powerDrain":20}})
}

#[test]
fn a_former_or_friendly_shipyard_cannot_issue_a_deadline() {
    let b = compile(
        "[BuildingTypes]\n10=NACNST\n11=NAYARD\n[VehicleTypes]\n12=DRED\n[NACNST]\nConstructionYard=yes\nFactory=BuildingType\n[NAYARD]\nFactory=UnitType\nNaval=yes\nPrerequisite=NACNST\nCost=800\n[DRED]\nNaval=yes\nPrerequisite=NAYARD\nCost=2000",
    );
    let mut v = view(32);
    v["players"] = json!([{"name":"own","country":"Russians","own":true},{"name":"other","country":"Arabs","own":false}]);
    let eta = |v: &Value| naval_deadline(&World::read(v).unwrap(), &b);
    let due = eta(&v).unwrap();
    v["allies"] = json!(["other"]);
    assert_eq!(eta(&v), None);
    v["allies"] = json!([{"id":"scout","owner":"other"}]);
    assert_eq!(eta(&v), None);
    v["allies"] = json!([{"id":"scout","owner":"friend"}]);
    assert_eq!(eta(&v), Some(due));
    v["allies"] = json!([]);
    v["players"][1]["defeated"] = json!(true);
    assert_eq!(eta(&v), None);
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn retail_siege_forecast_for_each_house() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        return;
    };
    let mut b = Book::load(
        &crate::rules::Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let mut v = view(16);
    for house in [
        "Americans",
        "Alliance",
        "French",
        "Germans",
        "British",
        "Africans",
        "Arabs",
        "Confederation",
        "Russians",
        "YuriCountry",
    ] {
        v["players"] = json!([{"own":false,"name":"other","country":house}]);
        let w = World::read(&v).unwrap();
        let due = naval_deadline(&w, &b).unwrap_or_else(|| panic!("{house}"));
        eprintln!("{house} {due}");
        assert!(due > 0);
    }
    b.tech
        .options(&json!({"currentOptions":{"techLevel":1}}))
        .unwrap();
    assert_eq!(naval_deadline(&World::read(&v).unwrap(), &b), None);
}
fn runner() -> Contact {
    let mut c = Contact::house("FERRY", Cell(40, 10));
    c.category = "vehicle".into();
    c.fixed = false;
    c.seen = 800;
    c.trail.samples = 3;
    c.trail.gap = 16;
    c.trail.velocity = Some(Cell(-2, 0));
    c.previous = Some(Cell(42, 10));
    c
}

#[test]
fn motion_is_clipped_to_rules_speed_and_expires() {
    let mut c = runner();
    assert_eq!(straight(&c, 832, 16), Some(Cell(32, 10)));
    assert_eq!(straight(&c, 799, 16), None);
    assert_eq!(straight(&c, 1041, 16), None);
    c.trail.velocity = Some(Cell(0, 0));
    assert_eq!(straight(&c, 832, 16), None);
    c.trail.velocity = None;
    assert_eq!(straight(&c, 832, 16), None);
    c.trail.velocity = Some(Cell(2, 0));
    c.trail.gap = 64;
    assert_eq!(straight(&c, 832, 16), None);
    c.trail.gap = 16;
    assert_eq!(straight(&c, 832, 16), Some(Cell(48, 10)));
}

#[test]
fn transport_projection_needs_a_live_owner_and_an_uninspected_approach() {
    let book = compile(
        "[VehicleTypes]\n11=FERRY\n[FERRY]\nNaval=yes\nSpeed=10\nPassengers=8\nCost=700\nStrength=300",
    );
    let v = view(832);
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    let mut k = Knowledge::default();
    k.contacts.push(runner());
    let ask = |k: &Knowledge, g: &Geography| questions(k, &w, g, &book, Policy::default());
    assert!(ask(&k, &g).is_empty());
    k.enemies.insert("foe".into(), Estimate::default());
    let before = ask(&k, &g);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].question, Question::Landing);
    let Cell(x, y) = before[0].at;
    let mut seen = view(816);
    seen["exploredTerrain"] = json!([{"x":x,"y":y,"cells":"g"}]);
    g.update(&World::read(&seen).unwrap());
    g.update(&w);
    assert!(ask(&k, &g).is_empty());
    k.contacts[0].trail.velocity = Some(Cell(2, 0));
    assert!(ask(&k, &Geography::default()).is_empty());
    assert_eq!(k.contacts.len(), 1);
}

#[test]
fn an_existing_heavy_aircraft_prompts_a_ground_probe_outside_the_flak_line() {
    let book = compile(
        "[BuildingTypes]\n50=FLAK\n[FLAK]\nPrimary=GunAA\n[GunAA]\nRange=5\nDamage=40\nROF=20\nProjectile=MissileAA\nWarhead=TestAA\n[MissileAA]\nAA=yes\nAG=no\n[TestAA]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%",
    );
    let mut v = view(832);
    let g = Geography::default();
    let mut k = Knowledge::default();
    let at = Cell(44, 28);
    k.enemies.insert("foe".into(), Estimate::default());
    let mut aa = Contact::house("FLAK", at);
    aa.seen = 832;
    k.contacts.push(aa);
    let ask = |v: &Value, k: &Knowledge| {
        let w = World::read(v).unwrap();
        questions(k, &w, &g, &book, Policy::default())
            .into_iter()
            .find(|p| p.question == Question::AirDefence)
    };
    assert!(ask(&v, &k).is_none());
    for code in crate::knowledge::HEAVY_AIR_CODES {
        v["units"] = json!([{"id":"h","type":code,"category":"vehicle","health":100,"x":9,"y":11}]);
        let q = ask(&v, &k).unwrap();
        assert!(!q.urgent());
        assert!(q.at.d(at) > 6 * 6);
        assert_eq!(k.contacts.len(), 1);
    }
    k.contacts[0].seen = 816;
    assert!(ask(&v, &k).is_none());
}

#[test]
fn mine_and_tech_search_use_distinct_evidence_without_granting_target_ids() {
    let book = compile(
        "[VehicleTypes]\n11=TRUCK\n[TRUCK]\nHarvester=yes\nSpeed=7\nStrength=200\nCost=800",
    );
    let v = view(832);
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    let ore = Cell(46, 10);
    g.atlas.fields.push(Field {
        pos: ore,
        cells: 18,
        gems: 1,
    });
    let mut k = Knowledge::default();
    let mut e = Estimate {
        capital: Some(Cell(90, 90)),
        ..Estimate::default()
    };
    e.belief.inferred_tech_bps = 10000;
    k.enemies.insert("foe".into(), e);
    k.contacts.push(Contact {
        code: "TRUCK".into(),
        ..runner()
    });
    let normal = questions(&k, &w, &g, &book, Policy::default());
    assert!(
        normal
            .iter()
            .any(|p| p.question == Question::Economy && p.at == ore)
    );
    assert!(normal.iter().any(|p| p.question == Question::Technology));
    let wealth = Policy {
        mode: MatchMode::Megawealth,
        ..Policy::default()
    };
    assert!(
        questions(&k, &w, &g, &book, wealth)
            .iter()
            .all(|p| p.question != Question::Economy)
    );
    k.enemies.get_mut("foe").unwrap().observed_labs = 1;
    assert!(questions(&k, &w, &g, &book, wealth).is_empty());
    assert_eq!(k.contacts[0].cell, Cell(40, 10));
}
#[test]
fn repeated_evidence_does_not_create_a_second_assignment() {
    let mut spots = Candidates::default();
    for n in 0..24 {
        spots.propose(Probe {
            at: Cell(30 + n * 9, 15),
            question: Question::Economy,
            priority: n,
        });
    }
    assert_eq!(spots.0.len(), KEEP);
    assert_eq!(spots.0[0].priority, 23);
    let other = Cell(30 + 23 * 9, 17);
    for _ in 0..32 {
        spots.propose(Probe {
            at: other,
            question: Question::Landing,
            priority: 30,
        });
    }
    assert_eq!(spots.0.len(), KEEP);
    assert_eq!(spots.0[0].at, other);
    assert!(spots.0.iter().skip(1).all(|p| p.at.d(other) >= SEPARATION));
}

#[test]
fn two_distinct_forward_posts_can_prompt_an_income_search_before_first_worker() {
    let b = compile(
        "[BuildingTypes]\n41=BUNKER\n[BUNKER]\nPrimary=GUNX\nStrength=700\n[GUNX]\nRange=6\nDamage=40\nROF=30",
    );
    let v = view(6000);
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    let ore = Cell(56, 40);
    let seam = Cell(79, 60);
    g.atlas.fields.push(Field {
        pos: ore,
        cells: 22,
        gems: 0,
    });
    g.ore.insert(seam, 400);
    g.atlas.lodes.push((Cell(17, 11), 20_000));
    let mut k = Knowledge::default();
    k.enemies.insert("foe".into(), Estimate::default());
    let first = Contact::house("BUNKER", Cell(70, 40));
    k.contacts.push(first.clone());
    let income = |k: &Knowledge, g: &Geography, policy| {
        questions(k, &w, g, &b, policy)
            .into_iter()
            .filter(|q| q.question == Question::Economy)
            .map(|q| q.at)
            .collect::<Vec<_>>()
    };
    let policy = Policy::default();
    assert!(income(&k, &g, policy).is_empty());
    k.contacts.push(first);
    assert!(income(&k, &g, policy).is_empty());
    k.contacts[1].cell = Cell(71, 42);
    k.contacts[1].owner = "other".into();
    assert!(income(&k, &g, policy).is_empty());
    k.contacts[1].owner = "foe".into();
    assert_eq!(income(&k, &g, policy), [ore, seam]);
    assert_eq!(k.enemies["foe"].workers, 0);
    assert!(k.enemies["foe"].capital.is_none());
    assert_eq!(k.contacts.len(), 2);
    assert!(
        income(
            &k,
            &g,
            Policy {
                mode: MatchMode::Megawealth,
                ..policy
            }
        )
        .is_empty()
    );
    g.atlas.oil_only = true;
    assert!(income(&k, &g, policy).is_empty());
    g.atlas.oil_only = false;
    k.contacts[1].quality = 15;
    assert!(income(&k, &g, policy).is_empty());
    k.contacts[1].quality = 100;
    k.enemies.clear();
    assert!(income(&k, &g, policy).is_empty());
}

#[test]
fn seeing_a_deposit_moves_search_to_its_unexplored_edges_and_full_coverage_retires_it() {
    let mut v = view(4560);
    let mut g = Geography::default();
    let at = Cell(55, 40);
    g.atlas.fields.push(Field {
        pos: at,
        cells: 18,
        gems: 0,
    });
    v["terrain"] = json!([{"x":55,"y":40,"kind":5}]);
    let evaluate = |g: &mut Geography, v: &Value| {
        let w = World::read(v).unwrap();
        g.update(&w);
        let mut out = Candidates::default();
        district::income(g, &w, Cell(70, 40), &mut out);
        out.0
    };
    let probes = evaluate(&mut g, &v);
    assert_eq!(probes.len(), 1);
    assert_ne!(probes[0].at, at);
    assert!(!g.visible(probes[0].at));
    for r in [4, 8] {
        for (x, y) in DIRECTIONS {
            v["terrain"]
                .as_array_mut()
                .unwrap()
                .push(json!({"x":55+r*x,"y":40+r*y,"kind":0}));
        }
    }
    assert!(evaluate(&mut g, &v).is_empty());
}
