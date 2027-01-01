use super::*;

const SYNTHETIC: &str = r#"
[General]
VeteranRatio=3
VeteranCombat=1.5
VeteranArmor=2
VeteranROF=50%
[VehicleTypes]
0=APOC
1=FV
2=HARV
3=DRON
[AircraftTypes]
1=A
[BuildingTypes]
1=PLANT
2=BASE
[InfantryTypes]
1=I
2=YURI
[APOC]
Armor=heavy
Strength=800
Cost=1750
Primary=Gun
Secondary=Flak
ElitePrimary=Elite
VeteranAbilities=STRONGER,ROF
EliteAbilities=FIREPOWER
Prerequisite=F,T
[Gun]
Damage=50
Range=6
ROF=40
Warhead=WH
Projectile=P
[WH]
Verses=25%,0%,1,100%,100%,80%,150%
[P]
AA=no
[Flak]
Damage=70
Range=8
ROF=60
Projectile=AA
[AA]
AA=yes
AG=no
[Elite]
Damage=100
Range=6
ROF=100
[A]
Strength=50
[FV]
TurretCount=2
Gunner=yes
WeaponCount=2
Weapon1=Gun
Weapon2=Boom
Passengers=1
SizeLimit=1
DeathWeapon=Fire
[I]
Size=1
IFVMode=1
[Fire]
Warhead=Blast
Damage=200
[Boom]
Warhead=Blast
Damage=900
ROF=1
Range=1
Suicide=yes
[Blast]
CellSpread=4
PercentAtMax=50%
[HARV]
Size=3
ImmuneToPsionics=yes
[YURI]
Primary=Mind
[Mind]
Damage=1
Warhead=Control
[Control]
MindControl=yes
[DRON]
Primary=Jump
[Jump]
Damage=50
Warhead=Para
[Para]
Parasite=yes
[PLANT]
Explodes=yes
DeathWeapon=Fire
DeathWeaponDamageModifier=0.5
Power=100
[BASE]
Armor=wood
"#;
pub(crate) fn compile(change: &str) -> Book {
    compile_art(change, "")
}
pub(crate) fn compile_art(change: &str, images: &str) -> Book {
    let mut i = Ini::new();
    let mut art = Ini::new();
    merge(&mut i, SYNTHETIC.as_bytes()).unwrap();
    merge(&mut i, change.as_bytes()).unwrap();
    if !images.is_empty() {
        merge(&mut art, images.as_bytes()).unwrap();
    }
    Book::compile(&i, &art).unwrap()
}
fn unit(b: &Book, k: &str) -> Stats {
    b.get(k, "vehicle", 0, None)
}

#[test]
fn omni_crusher_and_resistance_follow_interaction_predicate() {
    let b = compile(
        "[FV]
OmniCrusher=yes
[APOC]
Crushable=no",
    );
    let omni = unit(&b, "FV");
    let tank = unit(&b, "APOC");
    let plant = b.get("PLANT", "building", 0, None);
    assert!(omni.omni_crush && !omni.crush);
    assert!(omni.crushes(&tank, true));
    assert!(omni.definitely_crushes(&tank));
    assert!(!omni.crushes(&plant, false));
    let ordinary = unit(
        &compile(
            "[APOC]
Crusher=yes
[FV]
Crushable=no",
        ),
        "APOC",
    );
    assert!(!ordinary.crushes(&tank, false));

    let resistant = compile(
        "[FV]
OmniCrusher=yes
[APOC]
Crushable=no
OmniCrushResistant=yes",
    );
    let protected = unit(&resistant, "APOC");
    assert!(!unit(&resistant, "FV").crushes(&protected, false));
    assert!(!unit(&resistant, "FV").definitely_crushes(&protected));

    let posture = compile(
        "[APOC]
Crusher=yes
[I]
Crushable=yes
[YURI]
Crushable=yes
DeployedCrushable=no",
    );
    let apoc = unit(&posture, "APOC");
    let e1 = posture.get("I", "infantry", 0, None);
    let ggi = posture.get("YURI", "infantry", 0, None);
    assert!(apoc.crushes(&e1, false) && apoc.crushes(&e1, true));
    assert!(apoc.definitely_crushes(&e1));
    assert!(apoc.crushes(&ggi, false) && !apoc.crushes(&ggi, true));
    assert!(!apoc.definitely_crushes(&ggi));
    let bf = unit(
        &compile(
            "[FV]
OmniCrusher=yes
[YURI]
Crushable=yes
DeployedCrushable=no",
        ),
        "FV",
    );
    assert!(bf.definitely_crushes(&ggi));
}

#[test]
fn motion_and_target_lock_gates_vary_independently() {
    for (ini, locked, auto) in [
        ("", true, false),
        ("[APOC]\nOpportunityFire=yes", true, true),
        (
            "[APOC]\nOpportunityFire=yes\nCanPassiveAquire=no",
            true,
            false,
        ),
        ("[APOC]\nOpportunityFire=yes\nMobileFire=no", false, false),
        ("[APOC]\nOpportunityFire=yes\nmobilefire=no", true, true),
        (
            "[APOC]\nOpportunityFire=yes\n[Gun]\nFireWhileMoving=no",
            false,
            false,
        ),
        (
            "[APOC]\nOpportunityFire=yes\n[Gun]\nFireWhileMoving=no\nFireWhileMoving=yes",
            true,
            true,
        ),
        (
            "[APOC]\nOpportunityFire=yes\n[Gun]\nUseSparkParticles=yes",
            false,
            false,
        ),
    ] {
        let b = compile(ini);
        let s = unit(&b, "APOC");
        assert_eq!(s.mobile(s.primary, true), locked, "{ini}");
        assert_eq!(s.hit(&s).moving, auto, "{ini}");
    }
}
#[test]
fn elite_veteran_and_secondary_use_distinct_gates() {
    let b = compile("[APOC]\nOpportunityFire=true\n[Flak]\nFireWhileMoving=no");
    let a = unit(&b, "APOC");
    assert_eq!((a.hit(&a).damage, a.hit(&a).reload), (40, 40));
    let air = unit(&b, "A");
    assert_eq!(a.hit(&air).damage, 70);
    assert!(!a.hit(&air).moving);
    let v = b.get("APOC", "vehicle", 1, None);
    let e = b.get("APOC", "vehicle", 3, None);
    assert_eq!((v.full, v.hit(&a).reload), (1600, 20));
    assert_eq!(
        (e.hit(&a).damage, e.hit(&a).reload, e.full),
        (150, 50, 1600)
    );
    assert!(b.requires("APOC", "F"));
    assert!(!b.requires("APOC", "FF"));
}
#[test]
fn new_immunity_and_armor_take_priority_over_names() {
    let b = compile("[APOC]\nParasiteable=no\nArmor=flak\n[HARV]\nImmuneToPsionics=no");
    let a = unit(&b, "APOC");
    let h = unit(&b, "HARV");
    assert!(unit(&b, "YURI").can_control(&h));
    assert!(!unit(&b, "DRON").can_parasite(&a));
    assert_eq!(a.hit(&a).damage, 0);
    assert_eq!(a.hit(&unit(&b, "BASE")).damage, 75);
    assert!(!unit(&b, "DRON").can_parasite(&unit(&b, "BASE")));
    assert!(!b.known("ghost"));
    assert_eq!(unit(&b, "ghost").hit(&a).damage, 0);
}
#[test]
fn rider_switch_and_death_weapon_are_separate() {
    let b = compile("");
    let f = unit(&b, "FV");
    let i = unit(&b, "I");
    assert!(f.may_board(&i));
    assert!(!f.may_board(&unit(&b, "HARV")));
    assert!(!f.explodes);
    let loaded = b.get("FV", "vehicle", 0, Some("I"));
    assert!(loaded.hit(&i).suicide);
    assert_eq!(loaded.blast(&i).at(0), 200);
    let death = unit(&b, "PLANT").blast(&i);
    assert_eq!(
        (death.at(0), death.at(4 * SCALE), death.at(4 * SCALE + 1)),
        (100, 50, 0)
    );
    let changed = compile("[FV]\nSizeLimit=0\n[I]\nIFVMode=0");
    assert!(!unit(&changed, "FV").may_board(&i));
    assert!(!changed.get("FV", "vehicle", 0, Some("I")).hit(&i).suicide);
}
#[test]
fn malformed_or_ambiguous_inputs_stop() {
    for input in [
        "[Missing",
        "[Bad]\nX=\u{0000}",
        "[]",
        "[#include]\n1=unknown",
    ] {
        assert!(merge(&mut Ini::new(), input.as_bytes()).is_err(), "{input}");
    }
    assert!(Book::compile(&Ini::new(), &Ini::new()).is_err());
    assert!(
        Book::load(
            &Sources {
                layers: vec!["x".into()],
                ..Default::default()
            },
            None
        )
        .is_err()
    );
}

#[test]
fn burst_delays_belong_to_the_vehicle_type_and_follow_overlay_rules_at_all_ranks() {
    let b = compile(
        "[APOC]\nBurstDelay0=0\nBurstDelay1=11\nBurstDelay2=-2\nBurstDelay3=999999\n[Gun]\nBurstDelay1=6\n[I]\nBurstDelay0=3\n[A]\nBurstDelay1=9\n[BASE]\nBurstDelay2=0",
    );
    for rank in [0, 1, 3] {
        assert_eq!(
            b.get("APOC", "vehicle", rank, None).burst_delays,
            [0, 11, -1, 100000]
        );
    }
    for (code, category) in [
        ("I", "infantry"),
        ("A", "aircraft"),
        ("BASE", "building"),
        ("FV", "vehicle"),
        ("UNKNOWN", "vehicle"),
    ] {
        assert_eq!(b.get(code, category, 0, None).burst_delays, [-1; 4]);
    }
}

#[test]
fn vehicle_turn_rate_and_scan_delay_follow_effective_rules_independently_of_rank() {
    assert_eq!(Book::default().normal_targeting_delay, 0);
    assert_eq!(compile("").normal_targeting_delay, 27);
    for (value, expected) in [(0, 0), (5, 5), (254, 127), (-1, 0), (-255, 1)] {
        let b = compile(&format!(
            "[General]\nNormalTargetingDelay=13\n[APOC]\nROT={value}\n[P]\nROT=83"
        ));
        assert_eq!(b.normal_targeting_delay, 13);
        for rank in [0, 1, 3] {
            assert_eq!(b.get("APOC", "vehicle", rank, None).rot, expected);
        }
        assert_eq!(b.get("UNKNOWN", "vehicle", 0, None).rot, 0);
    }
}

#[test]
fn special_ability_facts_follow_the_rule_slots() {
    let b = compile(
        "[VehicleTypes]
10=BFRT
11=DISK
12=DLPH
[AircraftTypes]
10=SCHP
[InfantryTypes]
10=BORIS
11=SHK
12=ENGINEER
[BFRT]
Passengers=5
OpenTopped=yes
OmniCrusher=yes
OmniCrushResistant=yes
[SCHP]
IsSimpleDeployer=yes
DeployFire=yes
Primary=Gun
Secondary=Gun
[BORIS]
Primary=Gun
Secondary=Flare
AirstrikeTeam=2
[Flare]
Damage=1
Range=12
Warhead=AirstrikeFlare
[AirstrikeFlare]
Airstrike=yes
[SHK]
Primary=Gun
Secondary=AssaultBolt
[AssaultBolt]
Damage=10
Range=1
Warhead=ElectricAssault
[ElectricAssault]
ElectricAssault=yes
[DISK]
Primary=Gun
Secondary=DiskDrain
[DiskDrain]
Damage=1
Range=2
DrainWeapon=yes
[ENGINEER]
Primary=DefuseKit
[DefuseKit]
Damage=1
Range=1
Warhead=BombDisarm
[BombDisarm]
BombDisarm=yes
[DLPH]
Naval=yes
SensorsSight=8
",
    );
    let bfrt = b.facts("BFRT");
    assert!(bfrt.omni_crush && bfrt.omni_resistant);
    assert!(bfrt.open_top && bfrt.is_crew_carrier);
    assert!(bfrt.seats == 5);
    let schp = b.facts("SCHP");
    assert!(schp.deployer && schp.deployed_fire);
    let boris = b.facts("BORIS");
    assert!(boris.airstrike && boris.airstrike_team == 2);
    assert!(b.facts("SHK").electric_assault);
    assert!(b.facts("DISK").drain);
    assert!(b.facts("ENGINEER").bomb_disarm);
    assert_eq!(b.facts("DLPH").sensors_sight, 8);
}

#[test]
fn absent_general_keys_use_documented_stock_fallbacks() {
    let b = compile("");
    assert_eq!(b.build_speed, 700);
    assert_eq!(b.normal_targeting_delay, 27);
    assert_eq!(b.repair_period, 14); // 0.016 * 900 frames truncated
    assert_eq!(b.repair_percent, 150);
    assert_eq!(b.refund_rate, 500);
    assert_eq!(b.building_red, 25);
    assert_eq!(b.gather, 19); // HarvesterLoadRate=2 -> 2 * 9 + 1
    assert_eq!(b.builds, 54);
    assert_eq!((b.ore, b.gems), (25, 50));
    assert_eq!(b.shelter.range, 5 * SCALE);
}
