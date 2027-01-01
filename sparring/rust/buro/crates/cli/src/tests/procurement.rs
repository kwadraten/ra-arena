use super::*;
mod stolen;

fn trial(ablate: bool, alternative: bool) -> Vec<String> {
    let mut b = Bot {
        book: rules::tests::compile(
            "[VehicleTypes]\n5=HTNK\n6=V3\n[HTNK]\nCost=900\nArmor=heavy\nStrength=400\nSpeed=6\nPrimary=Gun\n[V3]\nCost=800\nArmor=light\nStrength=150\nSpeed=4\nSpawns=V3ROCKET\nSpawnsNumber=1\nPrimary=Loader\n[Loader]\nSpawner=yes\nDamage=1\nRange=18\nMinimumRange=5\nROF=150",
        ),
        ..Default::default()
    };
    let parse = |args: &[&str]| {
        options::Options::parse(args.iter().map(|s| std::ffi::OsString::from(*s)))
            .unwrap()
            .policy
    };
    let mut policy = parse(&[
        "--tune",
        "economy.normal_v3_count=2",
        "--tune",
        "economy.siege_v3_count=3",
    ]);
    if ablate {
        policy = parse(&[
            "--ablate",
            "exchange",
            "--tune",
            "economy.normal_v3_count=2",
            "--tune",
            "economy.siege_v3_count=3",
        ]);
    }
    b.policy = policy;
    let mut v = view();
    advance(&mut v, 520);
    v["buildings"] = json!([
        obj("y", "NACNST", 3),
        obj("r", "NAREFN", 7),
        obj("f", "NAWEAP", 11)
    ]);
    v["units"] = json!([
        obj("u1", "HTNK", 6),
        obj("u2", "HTNK", 7),
        obj("u3", "HTNK", 8)
    ]);
    v["actions"] = json!([{"id":"speculative","kind":"produce","category":"vehicle","type":"V3"}]);
    if alternative {
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"regular","kind":"produce","category":"vehicle","type":"HTNK"}));
    }
    b.decide(&v).unwrap()
}

#[test]
fn unpriced_spawn_effect_cannot_buy_its_way_ahead_of_a_supported_line_unit() {
    assert_eq!(trial(true, true), ["speculative"]);
    assert_eq!(trial(false, true), ["regular"]);
    assert!(trial(false, false).is_empty());
}

fn review(book: &rules::Book, v: &Value, code: &str) -> crate::exchange::procurement::Review {
    let w = world::World::read(v).unwrap();
    let mut r = tracking::Registry::default();
    let ids = r.advance(&w, book);
    let map = geography::Geography::default();
    let intel = strategic::Intel::read(&w, book, Default::default());
    let t = combat::Turn {
        w: &w,
        map: &map,
        book,
        intel: &intel,
        ids: &ids,
        policy: Default::default(),
    };
    let table = crate::exchange::procurement::Table::assess(&t, &Default::default());
    table.rows[code].clone()
}

fn scenario(code: &str, cat: &str) -> Value {
    let mut v = view();
    advance(&mut v, 420);
    v["units"] = json!([
        obj("a", "APOC", 5),
        obj("b", "APOC", 6),
        obj("c", "APOC", 7)
    ]);
    for u in v["units"].as_array_mut().unwrap() {
        u["category"] = json!("vehicle");
        u["health"] = json!(100);
    }
    v["buildings"] = json!([
        obj("y", "NACNST", 2),
        obj("r", "NAREFN", 6),
        obj("f", "NAWEAP", 10)
    ]);
    v["actions"] = json!([{"id":"buy","kind":"produce","category":cat,"type":code}]);
    v
}
fn enemy(code: &str, category: &str, x: i32) -> Value {
    json!({"id":format!("e{x}"),"type":code,"owner":"red","category":category,"x":x,"y":7,"health":100})
}

#[test]
fn controller_needs_a_viable_patient_screen_and_unclaimed_target() {
    let b = rules::tests::compile(
        "[YURI]\nArmor=flak\nCost=800\nStrength=100\nSpeed=5\n[Mind]\nRange=7\nROF=200\n[HARV]\nArmor=medium\nCost=1400\nStrength=1000\n[APOC]\nSpeed=6",
    );
    let mut v = scenario("YURI", "infantry");
    v["enemies"] = json!([enemy("APOC", "vehicle", 23)]);
    let on = review(&b, &v, "YURI");
    assert_eq!(
        (on.reason, on.benefit, on.admitted),
        ("reversible_control", 2275, true)
    );
    v["units"][2] = obj("d", "YURI", 11);
    assert!(!review(&b, &v, "YURI").admitted, "free existing slot");
    v["units"] = json!([]);
    assert!(!review(&b, &v, "YURI").admitted, "no screen");
    v = scenario("YURI", "infantry");
    v["enemies"] = json!([enemy("HARV", "vehicle", 23)]);
    assert!(!review(&b, &v, "YURI").admitted, "immunity");
    v["enemies"] = json!([enemy("APOC", "vehicle", 23)]);
    v["enemies"][0]["health"] = json!(5);
    assert!(!review(&b, &v, "YURI").admitted, "very low HP");
}

const RACK: &str = "[General]\nV3RocketType=CHILD\nV3RocketDamage=200\nV3RocketEliteDamage=400\nV3RocketTiltFrames=60\nV3RocketPauseFrames=0\n[CombatDamage]\nV3Warhead=Splash\nV3EliteWarhead=Splash\n[VehicleTypes]\n10=V3\n[V3]\nCost=800\nStrength=150\nArmor=light\nSpeed=4\nPrimary=Launch\nSpawns=CHILD\nSpawnsNumber=1\nSpawnRegenRate=400\n[Launch]\nDamage=1\nSpawner=yes\nRange=18\nMinimumRange=5\nROF=150\n[AircraftTypes]\n2=CHILD\n[CHILD]\nSpawned=yes\nMissileSpawn=yes\nArmor=light\nStrength=50\nSpeed=15\n[Splash]\nVerses=1,1,1,1,1,.7,1,1,.5,1,0\nCellSpread=1\nPercentAtMax=.25\n[BASE]\nCost=6000\nStrength=1000\n[APOC]\nSpeed=6\n[BuildingTypes]\n20=NACNST\n21=NAREFN\n22=NAWEAP\n[NACNST]\nConstructionYard=yes\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[NAWEAP]\nFactory=UnitType\n";
#[test]
fn launcher_quote_requires_a_finishable_site_and_no_observed_screen() {
    let mut v = scenario("V3", "vehicle");
    let b = rules::tests::compile(RACK);
    assert!(!review(&b, &v, "V3").admitted, "blind");
    for (x, hp, aa, admitted) in [
        (22, 30, false, true),
        (22, 100, false, false),
        (22, 30, true, false),
        (64, 30, false, false),
        (12, 30, false, false),
        (22, 30, false, true),
    ] {
        let mut site = enemy("BASE", "building", x);
        site["health"] = json!(hp);
        v["enemies"] = if aa {
            json!([site, enemy("APOC", "vehicle", 23)])
        } else {
            json!([site])
        };
        let q = review(&b, &v, "V3");
        assert_eq!(q.admitted, admitted, "x={x} hp={hp} aa={aa} {q:?}");
    }
}
#[test]
fn enemy_self_destruction_does_not_create_a_favorable_purchase() {
    let b = rules::tests::compile(
        "[VehicleTypes]\n9=DTRUCK\n[DTRUCK]\nStrength=100\nCost=1500\nPrimary=Boom\nSpeed=7\nArmor=heavy\n[APOC]\nSpeed=6\n[Gun]\nDamage=2",
    );
    let mut v = scenario("APOC", "vehicle");
    v["enemies"] = json!([enemy("DTRUCK", "vehicle", 28)]);
    let review = review(&b, &v, "APOC");
    assert_eq!(
        (review.scenarios, review.admitted),
        (2, false),
        "{review:?}"
    );
    assert!(review.benefit < 50, "{review:?}");
}

#[test]
fn siege_pressure_admits_distant_v3_and_respects_ablation() {
    let b = rules::tests::compile(RACK);
    let assess_with = |v: &Value, losses: usize, ablate: bool| {
        let w = world::World::read(v).unwrap();
        let mut r = tracking::Registry::default();
        let ids = r.advance(&w, &b);
        let map = geography::Geography::default();
        let policy = if ablate {
            options::Options::parse(["--ablate", "siege-shift"].into_iter().map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let mut intel = strategic::Intel::read(&w, &b, policy);
        intel.directive.operation.losses = losses;
        let t = combat::Turn {
            w: &w,
            map: &map,
            book: &b,
            intel: &intel,
            ids: &ids,
            policy,
        };
        crate::exchange::procurement::Table::assess(&t, &Default::default()).rows["V3"].clone()
    };
    let mut v = scenario("V3", "vehicle");
    let mut site = enemy("BASE", "building", 64);
    site["health"] = json!(80);
    v["enemies"] = json!([site]);
    v["units"].as_array_mut().unwrap().push(obj("v1", "V3", 9));
    // Under siege pressure, distant reachable site admits a second V3.
    let on = assess_with(&v, 1, false);
    assert!(on.admitted, "{on:?}");
    // Counterexample 1: no siege pressure keeps far/existing V3 un-admitted.
    assert!(!assess_with(&v, 0, false).admitted);
    // Counterexample 2: ablating siege-shift restores conservative block.
    assert!(!assess_with(&v, 1, true).admitted);
}
