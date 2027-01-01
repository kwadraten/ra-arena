use super::tests::compile;
use super::*;
#[test]
fn numbered_modes_never_fall_back_to_a_convenient_weapon() {
    let b = compile(
        "[APOC]\nTurretCount=1\nWeaponCount=4\nWeaponStages=2\nIsGattling=yes\nWeapon1=Gun\nWeapon2=Flak\nWeapon3=Elite\nEliteWeapon3=Gun\n",
    );
    let a = b.get("APOC", "vehicle", 0, None);
    let air = b.get("A", "aircraft", 0, None);
    assert_eq!(b.stage("APOC", a, 0).hit(&air).damage, 70);
    assert_eq!(b.stage("APOC", a, 1).hit(&air).damage, 0);
    assert_eq!(b.stage("APOC", a, 1).hit(&a).damage, 100);
    assert!(b.stage("APOC", a, 2).selected(&a).is_none());
    let e = b.get("APOC", "vehicle", 3, None);
    assert_eq!(b.stage("APOC", e, 1).primary.base, 50);
    assert_eq!(b.get("FV", "vehicle", 0, Some("unknown")).hit(&a).damage, 0);
    assert_eq!(b.get("FV", "vehicle", 0, None).hit(&a).damage, 40);
}

#[test]
fn a_fortress_keeps_its_hull_when_different_passengers_take_the_shot() {
    let book = compile(
        r#"
[CombatDamage]
OpenToppedDamageMultiplier=1.2
OpenToppedRangeBonus=2
[VehicleTypes]
4=CARRIER
[CARRIER]
Armor=heavy
Speed=4
Cost=2000
Passengers=5
SizeLimit=2
OpenTopped=yes
OmniCrusher=yes
Strength=600
VeteranAbilities=ROF,FIREPOWER
[InfantryTypes]
3=AAI
[AAI]
Primary=Flak
Size=1
[I]
Primary=Gun
VeteranAbilities=ROF,FIREPOWER
ElitePrimary=Elite
"#,
    );
    let hull = book.get("CARRIER", "vehicle", 3, None);
    let armor = book.get("APOC", "vehicle", 0, None);
    let plane = book.get("A", "aircraft", 0, None);
    for crew in [
        vec!["I".to_owned(), "AAI".to_owned()],
        vec!["AAI".to_owned(), "I".to_owned(), "I".to_owned()],
    ] {
        for (foe, code, dmg, rate, reach) in [(armor, "I", 48, 40, 8), (plane, "AAI", 84, 60, 10)] {
            let active = book.fortress_rider(hull, &crew, Some((foe, 5 * SCALE)));
            assert_eq!(active, Some(code), "{crew:?}");
            let armed = book.get("CARRIER", "vehicle", 3, active);
            let hit = armed.hit(&foe);
            assert_eq!(
                (hit.damage, hit.reload, hit.range),
                (dmg, rate, reach * SCALE),
                "{crew:?} {code}"
            );
            assert_eq!(
                (armed.full, armed.price, armed.speed, armed.armor),
                (600, 2000, hull.speed, hull.armor)
            );
            assert!(armed.fortress());
        }
    }
    for crew in [vec![], vec!["AAI".to_string()], vec!["UNKNOWN".to_string()]] {
        assert_eq!(book.fortress_rider(hull, &crew, Some((armor, SCALE))), None);
    }
    assert_eq!(
        book.fortress_rider(book.get("FV", "vehicle", 0, None), &["I".into()], None),
        None
    );
}

#[test]
fn passenger_and_immunity_are_independent_of_range() {
    let b = compile(
        "[HARV]\nOpenTopped=yes\nPassengers=3\nParasiteable=no\n[CombatDamage]\nOpenToppedRangeBonus=2\nOpenToppedDamageMultiplier=1.2\n[I]\nDeployer=yes\nDeployFire=yes\nPrimary=Gun\nSecondary=Flak\nOpenTransportWeapon=1\n",
    );
    let get = |id| b.get(id, "", 0, None);
    let truck = get("HARV");
    assert!(truck.immune_to_control() && truck.immune_to_parasite());
    assert!(!get("A").immune_to_control());
    assert!(!get("YURI").can_control(&get("A")));
    let i = get("I");
    assert!(b.rider(get("FV"), i).is_none());
    let ride = b.rider(truck, i).unwrap();
    let h = ride.hit(&get("A"));
    assert_eq!((h.damage, h.range), (84, 10 * SCALE));
    assert_eq!(ride.hit(&truck).damage, 0);
    assert_eq!(i.hit(&truck).damage, 12); // Synthetic default armor, 25% versus.
}

#[test]
fn channel_is_conditional_and_does_not_deal_health_damage() {
    let b = compile("[Gun]\nDamage=7\n[WH]\nTemporal=yes");
    let a = b.get("APOC", "vehicle", 0, None);
    let c = a.channel(&a).unwrap();
    assert_eq!(
        (c.updates, c.status, c.min, c.range),
        (1143, Status::Erase, 0, 6 * SCALE)
    );
    assert_eq!(a.hit(&a).damage, 0);
    assert!(a.channel(&b.get("I", "", 0, None)).is_none());
    let b = compile("[WH]\nPsychedelic=yes");
    let a = b.get("APOC", "vehicle", 0, None);
    assert_eq!(a.channel(&a).unwrap().updates, 40);
    assert!(a.channel(&b.get("HARV", "", 0, None)).is_none());
}

#[test]
fn ledger_separates_agent_loss_and_repair_and_transfer() {
    let b = compile(
        "[General]\nSpyPowerBlackout=100\nSpyMoneyStealPercent=50%\n[I]\nEngineer=yes\nCost=500\n[YURI]\nAgent=yes\nInfiltrate=yes\nCost=1000\n[BASE]\nCost=2000\nCapturable=yes\nSpyable=yes\nStorage=200\n[PLANT]\nSpyable=yes\nStorage=100\nUnitsCostBonus=.75\n[HARV]\nHarvester=yes\nStorage=20\n",
    );
    let get = |id| b.get(id, "", 0, None);
    let s = b.service(&get("I"), &get("BASE"), 25, None).unwrap();
    assert_eq!((s.net_enemy(), s.net_repair()), (500, 1000));
    let wallet = |cash| b.service(&get("YURI"), &get("BASE"), 100, cash).unwrap();
    assert_eq!(wallet(None).stolen, None);
    assert_eq!(wallet(Some(1201)).net_enemy(), 200);
    let p = b
        .service(&get("YURI"), &get("PLANT"), 100, Some(1000))
        .unwrap();
    assert_eq!((p.blackout, p.stolen), (100, None));
    assert_eq!(b.industry(&get("PLANT"), 901), Some(226));
    assert_eq!(b.load_value(&get("HARV"), 10, 10), Some(750));
    assert_eq!(b.load_value(&get("HARV"), 11, 10), None);
    assert_eq!(b.load_value(&get("BASE"), 10, 10), None);
}

#[test]
fn short_game_tracks_three_slots_separately_from_building_eligibility() {
    let b = compile(
        "[General]\nBaseUnit=FV, HARV, DRON, APOC\n[BASE]\nDontScore=yes\n[PLANT]\nInsignificant=yes",
    );
    for code in ["FV", "HARV", "DRON"] {
        assert!(b.base_unit(code))
    }
    for code in ["APOC", "AMCV", ""] {
        assert!(!b.base_unit(code))
    }
    for code in ["APOC", "BASE", "PLANT"] {
        assert!(!b.get(code, "", 0, None).counts_as_building())
    }
    assert!(b.get("BASE", "", 0, None).critical);
    let normal = compile("");
    assert!(normal.get("BASE", "", 0, None).counts_as_building());
    assert!(!normal.base_unit("AMCV"));
    assert!(Book::default().base_unit("PCV"));
}

#[test]
fn stock_tracking_separates_mobile_buildings_and_missing_art() {
    let mut ini = Ini::new();
    merge(&mut ini, b"[General]\nBaseUnit=X\n[VehicleTypes]\n1=X\n2=Y\n[X]\nStrength=200\n[Y]\nResourceGatherer=yes\n[InfantryTypes]\n[AircraftTypes]\n[BuildingTypes]\n1=BASE\n2=MINE\n[BASE]\nUndeploysInto=X\n[MINE]\nUndeploysInto=Y").unwrap();
    let mut art = Ini::new();
    for (layer, expected) in [
        ("", true),
        ("[BASE]\nFoundation=1x1", false),
        ("[BASE]\nFoundation=4x4", true),
    ] {
        merge(&mut art, layer.as_bytes()).unwrap();
        let b = Book::compile(&ini, &art).unwrap();
        assert_eq!(
            b.get("BASE", "building", 0, None).counts_as_building(),
            expected,
            "{layer}"
        );
        let mine = b.get("MINE", "building", 0, None);
        assert!(mine.critical && !mine.counts_as_building());
    }
}

#[test]
fn suicide_selects_one_payload_and_never_adds_the_trigger_damage() {
    let cases = [
        ("DeathWeapon=Fire", 100),
        ("DeathWeapon=Fire\nDeathWeaponDamageModifier=0", 0),
        ("", 450),
    ];
    for (layer, expected) in cases {
        let b = compile(&format!(
            "[I]\nPrimary=Boom\nDeathWeaponDamageModifier=.5\n{layer}"
        ));
        let a = b.get("I", "", 0, None);
        let d = b.get("BASE", "", 0, None);
        assert!(a.hit(&d).suicide);
        assert_eq!(a.blast(&d).damage, expected, "{layer}");
    }
    let b = compile(
        "[CombatDamage]\nDeathWeapon=Fire\n[BASE]\nExplodes=yes\nStrength=901\nDeathWeaponDamageModifier=.1",
    );
    let d = b.get("BASE", "", 0, None);
    assert_eq!(d.blast(&d).damage, 450);
    assert_eq!(b.get("FV", "", 0, None).blast(&d).damage, 0);
}

#[test]
fn support_tools_and_disguises_never_score_their_dummy_damage() {
    for mode in ["BombDisarm", "MakesDisguise"] {
        let b = compile(&format!("[I]\nPrimary=Gun\n[WH]\n{mode}=yes"));
        let agent = b.get("I", "", 0, None);
        let site = b.get("BASE", "", 0, None);
        assert_eq!(agent.hit(&site).damage, 0, "{mode}");
        assert_eq!(agent.primary.effect, Effect::Other);
        let patched = compile(&format!("[I]\nPrimary=Gun\n[WH]\n{mode}=no"));
        assert_eq!(patched.get("I", "", 0, None).hit(&site).damage, 75);
    }
}

#[test]
fn cruising_layer_and_deploy_slots_follow_rule_switches() {
    for (flag, expected) in [("yes", 70), ("no", 40)] {
        let b = compile(&format!(
            "[APOC]\nHoverAttack={flag}\n[HARV]\nIsSimpleDeployer=yes\nDeployFire=yes\nPrimary=Gun\nSecondary=Flak"
        ));
        let a = b.get("APOC", "", 0, None);
        assert_eq!(a.hit(&a).damage, expected, "{flag}");
        let h = b.get("HARV", "", 0, None);
        assert!(h.deployer && h.deploy_fire);
        assert_eq!((h.primary.base, h.deployed.base), (50, 70));
        assert_eq!(h.hit(&a).damage, if flag == "yes" { 0 } else { 40 });
    }
}

#[test]
fn invalid_air_wing_and_unknown_armor_block_payload_but_not_another_mode() {
    let layout = "[APOC]\nSecondary=Strike\nNavalTargeting=1\nSpawns=A\nSpawnRegenRate=400\nSpawnReloadRate=150\nSpawnsNumber=2\n[A]\nSpawned=yes\nNavalTargeting=2\nArmor=light\nPrimary=Payload\nAmmo=1\n[Payload]\nProjectile=P\nWarhead=Y\nDamage=60\nROF=2\nRange=5\n[Y]\nVerses=1,1,1,1,1,.5,1,1,1,1,1\n[HARV]\nNaval=yes\nUnderwater=yes\nArmor=heavy\nStrength=1000\n[Strike]\nSpawner=yes\nProjectile=Off\n[Off]\nAG=no";
    for (layer, valid) in [
        ("", true),
        ("[A]\nAmmo=3", false),
        ("[HARV]\nArmor=invalid", false),
        ("[A]\nSpawned=no", false),
        ("[P]\nInviso=yes", true),
    ] {
        let b = compile(&format!("{layout}\n{layer}"));
        let get = |code| b.get(code, "", 0, None);
        let boat = get("APOC");
        let wave = b.sortie("APOC", &boat, &get("HARV"));
        assert_eq!(wave.is_some(), valid, "{layer}");
        if let Some(s) = wave {
            assert_eq!((s.passes, s.damage, s.reload, s.refill), (2, 30, 150, 400));
            assert_eq!(
                s.delivered(1, 1000),
                if layer.is_empty() { 150 } else { 30 }
            );
        }
        assert_eq!(boat.hit(&boat).damage, 40);
        assert_eq!(boat.hit(&get("HARV")).damage, 0);
    }
}

fn retail_production(b: &Book) {
    use super::unlocks::tests::state;
    // Nominal frames for all 54 production steps. No waiting for credits,
    // paused queue, delivery or flight time is included.
    for (code, cost, single, dual, low, outage) in [
        ("DRON", 500, 270, 216, 378, 594),
        ("HTK", 500, 270, 216, 378, 594),
        ("YTNK", 600, 324, 270, 432, 702),
        ("JUMPJET", 600, 324, 270, 432, 702),
        ("ORCA", 1200, 702, 594, 918, 1458),
        ("BEAG", 1200, 702, 594, 918, 1458),
    ] {
        let unit = b.get(code, "", 0, None);
        assert_eq!(unit.price, cost, "{code}");
        for (plants, power, frames) in [
            (0, 100, 0),
            (1, 100, single),
            (2, 100, dual),
            (1, 99, low),
            (1, 0, outage),
        ] {
            let period = crate::production::period_for(b, unit, plants, (power, 100));
            assert_eq!(period * 54, frames, "{code} {plants} {power}");
            if power == 100 {
                assert_eq!(
                    b.duration(unit, plants),
                    (plants > 0).then_some(frames as i32),
                    "{code} {plants}"
                );
            }
        }
    }
    for (house, factory, soviet, yuri) in [
        ("Arabs", "NAWEAP", true, false),
        ("YuriCountry", "NAWEAP", true, false),
        ("YuriCountry", "YAWEAP", false, true),
        ("British", "GAWEAP", false, false),
    ] {
        let v = state(&[factory], house);
        let w = World::read(&v).unwrap();
        let tech = b.unlocks(&w, false);
        for code in ["HTK", "DRON"] {
            assert_eq!(tech.possible(code, &[]), soviet, "{house} {factory} {code}");
        }
        assert_eq!(tech.possible("YTNK", &[]), yuri, "{house} {factory}");
    }
    let v = state(&["GAPILE"], "British");
    let w = World::read(&v).unwrap();
    let tech = b.unlocks(&w, false);
    assert!(tech.opens("JUMPJET", &["NARADR"]));
    assert!(!tech.possible("ORCA", &["NARADR"]));

    for (house, field, jet, barred) in [
        ("British", "GAAIRC", "ORCA", "BEAG"),
        ("Americans", "AMRADR", "ORCA", "BEAG"),
        ("Alliance", "GAAIRC", "BEAG", "ORCA"),
    ] {
        let mut v = state(&[field], house);
        for (tail, available) in [(2, true), (3, false), (2, true)] {
            v["production"] = serde_json::json!([{
                "category":"aircraft", "type":jet, "state":"active", "queued":tail
            }]);
            let w = World::read(&v).unwrap();
            let tech = b.unlocks(&w, false);
            assert_eq!(tech.possible(jet, &[]), available, "{jet} {tail}");
            assert_eq!(tech.opens(jet, &[field]), !available, "{jet} {tail}");
            assert!(!tech.possible(barred, &[field]));
        }
    }
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn retail_cross_domain_cases() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        eprintln!("SKIP missing BURO_RULES_INI");
        return;
    };
    let b = Book::load(
        &Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    retail_production(&b);
    let get = |id| b.get(id, "", 0, None);
    let tank = get("HTNK");
    let site = get("NAWEAP");
    for id in [
        "NACNST", "GACNST", "YACNST", "NATBNK", "NABNKR", "CAEAST01", "YAPSYT",
    ] {
        assert!(get(id).counts_as_building(), "{id}");
    }
    for id in [
        "CAOILD", "CAHOSP", "CAAIRP", "CAOUTP", "YAREFN", "SMIN", "AMCV",
    ] {
        assert!(!get(id).counts_as_building(), "{id}");
    }
    for id in ["AMCV", "SMCV", "PCV"] {
        assert!(b.base_unit(id));
    }
    assert!(!b.base_unit("SMIN"));
    // Stock radius 10 (+half a cell), initial level 500, no decay
    // in 48 frames. At distance 5 the integer level is 261. Each of
    // three pulses deals 52 to unarmored infantry or 5 to heavy armor.
    let field = b.radiation.as_ref().unwrap();
    let eruption = get("DESO").deployed;
    for (id, distance, expected) in [
        ("E1", 0, 300),
        ("E1", 5, 156),
        ("HTNK", 5, 15),
        ("DRON", 0, 0),
        ("DESO", 0, 0),
        ("NAWEAP", 0, 0),
        ("E1", 11, 0),
    ] {
        assert_eq!(
            field.exposure(eruption, &get(id), distance * distance),
            expected,
            "{id} at {distance}"
        );
    }
    assert_eq!(b.child_type("V3"), Some("V3ROCKET"));
    assert_eq!(b.child_type("DEST"), Some("ASW"));
    assert_eq!(b.child_type("CARRIER"), Some("HORNET"));
    assert_eq!(b.child_type("HTNK"), None);
    for (id, radius, damage) in [("TERROR", 2, 112), ("DTRUCK", 8, 150)] {
        let a = get(id);
        assert!(a.hit(&tank).suicide);
        assert_eq!(
            (a.blast(&tank).radius, a.blast(&tank).damage),
            (radius * SCALE, damage)
        );
    }
    let garrison = b.shelter.manned(get("NABNKR"), get("E1"), 5);
    assert_eq!(
        (
            garrison.primary.base,
            garrison.primary.reload,
            garrison.primary.range
        ),
        (36, 2, 5 * SCALE)
    );
    assert_eq!(
        b.shelter.manned(get("NABNKR"), get("GGI"), 1).primary.base,
        0
    );
    let bunker = b.shelter.manned(get("NATBNK"), tank, 1);
    assert_eq!(
        (bunker.primary.base, bunker.primary.range),
        (117, tank.primary.range + 2 * SCALE)
    );
    for c in ["ENGINEER", "SENGINEER", "YENGINEER", "SPY"] {
        let agent = get(c);
        assert_eq!(agent.hit(&tank).damage, 0, "{c}");
        assert_eq!(agent.hit(&site).damage, 0, "{c}");
    }
    for c in ["SHAD", "SCHP"] {
        assert!(get(c).air);
        assert!(!get("YURI").can_control(&get(c)));
        assert!(get("YAGGUN").hit(&get(c)).damage > 0);
    }
    assert!(get("SCHP").deployed.range > get("SCHP").primary.range);
    for (code, target, events, hp, payload) in [
        ("CARRIER", site, 5, 75, 600),
        ("V3", site, 1, 50, 200),
        ("BSUB", site, 1, 50, 340),
        ("DRED", site, 1, 50, 510),
        ("DEST", get("BSUB"), 5, 30, 250),
    ] {
        let s = b
            .sortie(code, &get(code), &target)
            .unwrap_or_else(|| panic!("{code}"));
        assert_eq!(
            (s.events_per_pass, s.child_hp, s.delivered(s.passes, 10000)),
            (events, hp, payload),
            "{code}"
        );
        assert_eq!(s.delivered(0, 1000), 0);
        assert_eq!(s.delivered(8, 5), 5);
        assert_eq!(get(code).hit(&target).damage, 0, "{code}");
    }
    assert!(b.sortie("DEST", &get("DEST"), &tank).is_none());
    assert!(get("BSUB").hit(&get("DEST")).damage > 0);
    assert!(get("YAGGUN").gattling() && get("GGI").infantry());
    for (rank, depth, count, damage) in [(0, 1, 5, 30), (3, 1, 5, 50), (3, 2, 3, 30)] {
        let (n, gun) = b.fragments("SREF", rank, depth).unwrap();
        assert_eq!((n, gun.base), (count, damage));
    }
    assert!(b.fragments("SREF", 0, 2).is_none());
    assert!(b.fragments("SREF", 3, 0).is_none());
    assert_eq!(get("SREF").primary.base, 100);
    assert_eq!(b.get("SREF", "", 3, None).primary.base, 150);
    assert!(get("YAGGUN").hit(&get("HORNET")).damage > 0);
    assert!(get("YAGGUN").hit(&tank).damage > 0);
    for (id, range) in [("MIND", 6), ("YURI", 7), ("YURIPR", 7), ("YAPSYT", 7)] {
        assert!(get(id).can_control(&tank), "{id}");
        assert_eq!(get(id).primary.range, range * SCALE);
    }
    assert!(
        b.rider(get("BFRT"), get("YURI"))
            .unwrap()
            .can_control(&tank)
    );
    assert!(
        !b.rider(get("BFRT"), get("YURIPR"))
            .unwrap()
            .can_control(&tank)
    );
    assert!(!b.get("FV", "", 0, Some("YURI")).can_control(&tank));
    assert!(get("SQD").can_parasite(&get("DRED")));
    assert!(!get("SQD").can_parasite(&get("DLPH")));
    assert!(get("SQD").hit(&get("DLPH")).damage > 0);
    assert!(get("DRON").can_parasite(&tank));
    assert_eq!(get("CAOS").channel(&tank).unwrap().updates, 300);
    assert_eq!(get("IVAN").channel(&tank).unwrap().updates, 450);
    assert_eq!(get("TELE").channel(&tank).unwrap().status, Status::Lift);
    assert!(get("TELE").hit(&site).damage > 0);
    assert_eq!(
        get("DISK").channel(&get("NAREFN")).unwrap().status,
        Status::Drain
    );
    assert!(get("DISK").channel(&get("YAREFN")).is_none());
    assert_eq!(b.load_value(&get("HARV"), 40, 0), Some(1000));
    assert_eq!(b.industry(&get("NAINDP"), 900), Some(225));
    assert_eq!(get("HTNK").primary.flight(1024), Some(14));
    assert_eq!(get("YTNK").primary.flight(1024), Some(0));
    let all = b
        .registered
        .keys()
        .map(|code| (code, get(code)))
        .collect::<Vec<_>>();
    assert_eq!(all.len(), 559);
    let mut counts = BTreeMap::new();
    for &(code, a) in &all {
        for &(target, d) in &all {
            let class = if !a.body_known || !d.body_known {
                "unknown_body"
            } else {
                let hit = a.hit(&d);
                let options = [
                    ("direct", hit.damage > 0),
                    ("control", a.can_control(&d)),
                    ("parasite", a.can_parasite(&d)),
                    ("channel", a.channel(&d).is_some()),
                    ("child", b.sortie(code, &a, &d).is_some()),
                ];
                let mut matches = options.iter().filter(|x| x.1);
                let kind = matches.next().map_or("other", |x| x.0);
                assert!(
                    matches.next().is_none(),
                    "overlap {code}->{target} {options:?}"
                );
                kind
            };
            *counts.entry(class).or_insert(0usize) += 1;
        }
    }
    assert_eq!(counts.values().sum::<usize>(), 312481);
    eprintln!("stock, rookie, nominal layer, no passengers {counts:?}");
}
