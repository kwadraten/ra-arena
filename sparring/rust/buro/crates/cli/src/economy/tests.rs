use super::*;
use crate::{options::Overrides, params::P};

#[test]
fn a_firing_post_tracks_the_visible_assault_even_when_the_base_is_elsewhere() {
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
    };
    use serde_json::json;

    let book = compile(
        r#"
[BuildingTypes]
1=YARD
2=GUN
3=HOUSE
4=LAB
5=SKY
[InfantryTypes]
1=E2
[YARD]
ConstructionYard=yes
Strength=1000
[GUN]
Primary=Rifle
Strength=400
Cost=500
[SKY]
Primary=Air
Strength=400
Cost=500
[Air]
Projectile=AA
Damage=55
Range=10
ROF=12
[AA]
AA=yes
AG=no
[HOUSE]
CanBeOccupied=yes
CanOccupyFire=yes
MaxNumberOccupants=5
Cost=500
Strength=600
[LAB]
Strength=500
[E2]
Cost=100
Strength=125
Primary=Rifle
Occupier=yes
Speed=4
[Rifle]
Damage=22
Range=5
ROF=20
Warhead=WH
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
"#,
    );
    let mut ids = Registry::default();
    for (step, (code, x, y, attackers, ahead)) in [
        ("GUN", 1, 0, 16, true),
        ("GUN", -1, 0, 16, true),
        ("HOUSE", 0, 1, 28, true),
        ("HOUSE", 0, -1, 28, true),
        ("SKY", 1, 0, 28, false),
        ("LAB", 1, 0, 28, false),
        ("GUN", 0, -1, 16, true),
    ]
    .into_iter()
    .enumerate()
    {
        // The visible attack is nine cells away. The two plots are at
        // +/- six. The old map prior points exactly the wrong way.
        let foes = (0..attackers)
            .map(|i| {
                json!({"id":format!("f{i}"),"category":"infantry",
            "type":"E2","x":25+9*x + y*(i%3-1),"y":25+9*y + x*(i%3-1),"health":100})
            })
            .collect::<Vec<_>>();
        let offer = |id: &str, d: i32| {
            json!({"id":id,"category":if code=="LAB" {"building"} else {"defense"},
            "kind":"place","type":code,"x":25+d*x,"y":25+d*y})
        };
        let v = json!({"tick":300+step,"frame":4800+16*step,"rally":[25-20*x,25-20*y],"maxOrdersPerStep":4,
            "buildings":[{"id":"yard","category":"building","type":"YARD","x":25,"y":25}],
            "actions":[offer("back",-6),offer("front",6)],"units":[],"production":[],"terrain":[],
            "enemies":foes,"neutralBuildings":[],"economy":{"credits":3500,"powerOutput":200,"powerDrain":30}});
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.atlas.opposite = Some(w.rally);
        let tracks = ids.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let turn = Turn {
            w: &w,
            map: &map,
            ids: &tracks,
            book: &book,
            intel: &intel,
            policy: Default::default(),
        };
        let mut proposals = Vec::new();
        plan(
            &turn,
            &Default::default(),
            &Default::default(),
            Default::default(),
            &Default::default(),
            &mut Default::default(),
            &mut proposals,
        );
        let sent = crate::execute::resolve(&w, proposals);
        assert_eq!(
            sent,
            [if ahead { "front" } else { "back" }],
            "{step} {code} from ({x},{y})"
        );
    }
}

#[test]
fn a_held_gun_needs_no_site_search_while_the_other_lane_remains_independent() {
    use crate::{
        combat::Activity, geography::Geography, rules::tests::compile, strategic::Intel,
        tracking::Registry,
    };
    use serde_json::json;

    let book = compile(
        "[BuildingTypes]\n10=YARD\n11=GUN\n12=GEN\n[YARD]\nConstructionYard=yes\nStrength=1000\n[GUN]\nStrength=300\n[GEN]\nPower=200\nStrength=500",
    );
    let mut ids = Registry::default();
    for (step, (case, held, other, visible, expected)) in [
        ("held", true, false, true, vec![]),
        ("construction", true, true, true, vec!["plant"]),
        ("released", false, false, true, vec!["gun"]),
        ("both", false, true, true, vec!["plant", "gun"]),
        ("lost offers", false, false, false, vec![]),
        ("held again", true, false, true, vec![]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = json!({"tick":300+step,"frame":4800+16*step,"rally":[8,7],"maxOrdersPerStep":5,
            "buildings":[{"id":"yard","category":"building","type":"YARD","x":10,"y":8}],
            "actions":[], "units":[], "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
            "economy":{"credits":6000,"powerOutput":200,"powerDrain":30}});
        let actions = v["actions"].as_array_mut().unwrap();
        if visible {
            actions.push(
                json!({"id":"gun","kind":"place","type":"GUN","category":"defense","x":9,"y":7}),
            );
        }
        if other {
            actions.push(json!({"id":"plant","kind":"place","type":"GEN","category":"building","x":12,"y":10}));
        }
        let w = World::read(&v).unwrap();
        let map = Geography::default();
        let tracks = ids.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            ids: &tracks,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Default::default(),
        };
        let mut tasks = Activity {
            reserve: if held {
                crate::takeover::Reserve::Waiting
            } else {
                crate::takeover::Reserve::Open
            },
            ..Default::default()
        };
        let mut proposals = vec![];
        plan(
            &t,
            &Default::default(),
            &Default::default(),
            Default::default(),
            &Default::default(),
            &mut tasks,
            &mut proposals,
        );
        let mut sent = crate::execute::resolve(&w, proposals);
        sent.sort();
        let mut wanted = expected;
        wanted.sort();
        assert_eq!(sent, wanted, "{case}");
        assert_eq!(tasks.layout.is_some(), !wanted.is_empty(), "{case}");
    }
}

#[test]
fn oil_only_stationary_mobile_proc_outlives_the_relocation_grace() {
    use crate::{
        geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
    };
    use serde_json::json;
    let rules = "[General]\nPrerequisiteProcAlternate=SMIN\n[InfantryTypes]\n1=CREW\n[CREW]\nSlaved=yes\nSpeed=4\nStorage=4\n[VehicleTypes]\n1=SMIN\n2=HARV\n3=CMIN\n[HARV]\nHarvester=yes\n[CMIN]\nHarvester=yes\n[SMIN]\nDeploysInto=YAREFN\nEnslaves=CREW\nSlavesNumber=5\nSlaveReloadRate=25\nSpeed=4\n[BuildingTypes]\n1=YAREFN\n2=YACNST\n[YACNST]\nConstructionYard=yes\n[YAREFN]\nCost=1750\nUndeploysInto=SMIN\nEnslaves=CREW\nSlavesNumber=5\nSlaveReloadRate=25\n";
    for (worker, dry, alternate, replace) in [
        ("SMIN", true, true, false),
        ("SMIN", false, true, true),
        ("SMIN", true, false, true),
        ("HARV", true, true, true),
        ("CMIN", true, true, true),
    ] {
        let book = compile(&rules.replace(
            "Alternate=SMIN",
            if alternate {
                "Alternate=SMIN"
            } else {
                "Alternate=OTHER"
            },
        ));
        let mut map = Geography::default();
        map.atlas.oil_only = dry;
        let mut ids = Registry::default();
        let mut market = Investment::default();
        for f in [2032, 2176, 2320, 2400, 2416, 2432] {
            let mut v = json!({"tick":f/16,"frame":f,"rally":[8,7],"maxOrdersPerStep":5,
                "buildings":[{"id":"yard","category":"building","type":"YACNST","x":10,"y":8}],
                "units":[{"id":"truck","type":worker,"category":"vehicle","x":6,"y":8,"health":100}],
                "actions":[{"id":"build","kind":"produce","category":"building","type":"YAREFN"}],
                "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
                "economy":{"credits":6000,"powerOutput":200,"powerDrain":30}});
            if f == 2432 {
                v["units"] = json!([]);
            }
            let w = World::read(&v).unwrap();
            let tracks = ids.advance(&w, &book);
            let intel = Intel::read(&w, &book, Default::default());
            let t = Turn {
                w: &w,
                book: &book,
                map: &map,
                ids: &tracks,
                intel: &intel,
                policy: Default::default(),
            };
            let mut tasks = crate::combat::Activity::default();
            market.observe(&t, &mut tasks);
            if f < 2400 {
                continue;
            }
            let mut orders = vec![];
            plan(
                &t,
                &market,
                &Default::default(),
                Default::default(),
                &Default::default(),
                &mut tasks,
                &mut orders,
            );
            let sent = crate::execute::resolve(&w, orders);
            let grace = worker == "SMIN" && alternate && f < 2416;
            assert_eq!(
                sent == ["build"],
                f == 2432 || replace && !grace,
                "{worker} dry={dry} alternate={alternate} f={f} {sent:?}"
            );
        }
    }
}

fn legacy_policy() -> EconomyPolicy {
    EconomyPolicy {
        repair_hp_critical: 100,
        repair_hp_normal: 85,
        repair_installments_critical: 2,
        repair_installments_normal: 4,
        repair_installment_floor: 100,
        allocate_window: 384,
        urgent_priority: 235,
        urgent_vehicle_priority: 220,
        power_cash_gate: 600,
        nuclear_cash_gate: 2200,
        power_radar_tanks: 2,
        power_radar_siege_tanks: 1,
        power_lab_tanks: 4,
        power_lab_siege_tanks: 2,
        power_siege_cash: 2000,
        airfield_radar_cash: 1800,
        miner_cash_gate: 0,
        industry_refinery_cash: 1800,
        refinery_gain_min: 800,
        refinery_expand_cash: 3400,
        refinery_expand_miners: 9,
        refinery_expand_tanks: 8,
        refinery_max_refs: 6,
        radar_cash_gate: 900,
        radar_tanks: 2,
        radar_pressure_tanks: 4,
        lab_cash_gate: 1800,
        lab_miners: 2,
        lab_tanks: 3,
        lab_shift_cash: 1450,
        lab_shift_tanks: 2,
        lab_super_tanks: 2,
        lab_super_cash: 2500,
        expand_cash_gate: 900,
        second_factory_tanks: 4,
        expand_miners: 2,
        expand_tanks: 2,
        tank_utility_scale_bps: 14000,
        tank_spawner_utility: 900,
        tank_fallback_utility: 400,
        tank_speed_offset: 8,
        tank_counter_divisor: 4,
        aa_air_tank_divisor: 5,
        aa_tank_threshold: 5,
        aa_tank_divisor: 6,
    }
}

#[test]
fn economy_policy_defaults_match_legacy_literals() {
    assert_eq!(EconomyPolicy::read(&Overrides::default()), legacy_policy());
}

#[test]
fn economy_policy_reads_tuned_parameters() {
    let mut overrides = Overrides::default();
    for (name, value) in [
        ("economy.repair_hp_normal", 70),
        ("economy.allocate_window", 512),
        ("economy.allocate_urgent_priority", 240),
        ("economy.lab_cash_gate", 2000),
        ("economy.tank_utility_scale_bps", 15000),
        ("economy.aa_tank_threshold", 6),
    ] {
        overrides.params.set(name, value).unwrap();
    }
    let tuned = EconomyPolicy::read(&overrides);
    let mut expected = legacy_policy();
    expected.repair_hp_normal = 70;
    expected.allocate_window = 512;
    expected.urgent_priority = 240;
    expected.lab_cash_gate = 2000;
    expected.tank_utility_scale_bps = 15000;
    expected.aa_tank_threshold = 6;
    assert_eq!(tuned, expected);
}

#[test]
fn cli_tune_accepts_economy_campaign_and_belief_parameters() {
    let opts = crate::options::Options::parse(
        [
            "--tune",
            "economy.repair_hp_normal=70",
            "--tune",
            "campaign.opening_oil_radius=500",
            "--tune",
            "belief.weight_lab=900",
        ]
        .map(std::ffi::OsString::from),
    )
    .unwrap();
    assert_eq!(opts.policy.knobs.get(P::EconomyRepairHpNormal), 70);
    assert_eq!(opts.policy.knobs.get(P::CampaignOpeningOilRadius), 500);
    assert_eq!(opts.policy.knobs.get(P::BeliefWeightLab), 900);
    for bad in [
        "economy.repair_hp_critical=101",
        "campaign.opening_oil_radius=20001",
        "belief.coverage_dark_pct=101",
        "no.such=1",
    ] {
        assert!(
            crate::options::Options::parse(["--tune", bad].map(std::ffi::OsString::from)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn only_units_that_call_planes_are_left_out() {
    let book = crate::rules::tests::compile(
        "[InfantryTypes]\n10=BORIS\n11=TANY\n[VehicleTypes]\n10=HTNK\n[BORIS]\nPrimary=AKM\nSecondary=Flare\nAirstrikeTeam=2\n[TANY]\nPrimary=AKM\n[Flare]\nDamage=1\nROF=60\nRange=12\nWarhead=AirstrikeFlare\n[AirstrikeFlare]\nAirstrike=yes\n[AKM]\nDamage=65\nROF=20\nRange=7\nWarhead=BORISWH\n[BORISWH]\nVerses=100%,100%,100%",
    );
    assert!(calls_planes(&book, "BORIS"));
    assert!(!calls_planes(&book, "TANY"), "a commando without planes");
    assert!(!calls_planes(&book, "HTNK"));
    assert!(!calls_planes(&book, "UNKNOWN"));
}

#[test]
fn national_armor_respects_the_current_line_ranking_and_recovers() {
    use crate::{
        campaign::Country,
        exchange::procurement::{Review, Table},
    };
    for (country, special, line) in [
        (Country::Germany, "TNKD", "MTNK"),
        (Country::Russia, "TTNK", "HTNK"),
    ] {
        let mut prices = Table::default();
        let pick = |t: &Table| national_tank(country, t, t.best_line());
        assert_eq!(pick(&prices), Some(special), "{country:?} no reviews");
        let evaluated = |gain| Review {
            admitted: gain > 0,
            benefit: gain,
            cost: 1000,
            targets: 1,
            scenarios: 2,
            ..Review::default()
        };
        prices.rows.insert(special.into(), evaluated(0));
        assert_eq!(pick(&prices), None, "{country:?} unfavorable exchange");
        prices.rows.insert(line.into(), evaluated(800));
        prices.rows.insert(special.into(), evaluated(400));
        assert_eq!(pick(&prices), None, "{country:?} main tank better");
        prices.rows.insert(special.into(), evaluated(900));
        assert_eq!(pick(&prices), Some(special), "{country:?} opportunity");
        prices.rows.get_mut(special).unwrap().timing = 1024;
        assert_eq!(pick(&prices), None, "{country:?} slow queue");
        prices.rows.insert(special.into(), Review::default());
        assert_eq!(
            pick(&prices),
            Some(special),
            "{country:?} no comparable targets"
        );
    }
    for country in [
        Country::Unknown,
        Country::Iraq,
        Country::Korea,
        Country::Yuri,
    ] {
        assert_eq!(
            national_tank(country, &Table::default(), None),
            None,
            "{country:?}"
        );
    }
}
