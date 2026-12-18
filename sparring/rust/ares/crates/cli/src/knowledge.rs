//! L2 gameplay knowledge. Rows are typed and carry their source notes.
//! Rule-derived facts in `rules::catalog` remain authoritative: a code-name
//! row is only an override/example and is validated against those facts before
//! it can enable behavior.

use crate::rules::{Book, Kind, TypeFacts};
#[cfg(test)]
use crate::rules::{Lane, Role};
use crate::world::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mechanic {
    Airstrike,
    Drain,
    ElectricAssault,
    Deploy,
    BombDisarm,
    MakesDisguise,
    LimboLaunch,
    Sensors,
}

#[allow(dead_code)]
pub struct MechanicRow {
    pub mechanic: Mechanic,
    pub source: &'static str,
    /// Stock examples used by the knowledge tests. These names never grant
    /// the mechanic; `supports` must agree with the compiled rule facts.
    pub examples: &'static [&'static str],
}

/// Action priority order for `special`. Each row is documented from the
/// retail object/weapon definitions or the local research notes.
pub const MECHANICS: &[MechanicRow] = &[
    MechanicRow {
        mechanic: Mechanic::Airstrike,
        source: "rulesmd [BORIS] AirstrikeTeam/AirstrikeTeamType; [Flare] Warhead=AirstrikeFlare Airstrike=yes; research/human/OBJECTS.md BORIS",
        examples: &["BORIS"],
    },
    MechanicRow {
        mechanic: Mechanic::Drain,
        source: "rulesmd [DISK] Secondary=DiskDrain; [DiskDrain] DrainWeapon=yes; research/human/OBJECTS.md DISK",
        examples: &["DISK"],
    },
    MechanicRow {
        mechanic: Mechanic::ElectricAssault,
        source: "rulesmd [SHK] Secondary=AssaultBolt; [ElectricAssault] ElectricAssault=yes; research/human/OBJECTS.md",
        examples: &["SHK"],
    },
    MechanicRow {
        mechanic: Mechanic::Deploy,
        source: "rulesmd [SCHP] IsSimpleDeployer=yes DeployFire=yes; Secondary=160mm range 12; research/human/OBJECTS.md SCHP",
        examples: &["SCHP"],
    },
    MechanicRow {
        mechanic: Mechanic::BombDisarm,
        source: "rulesmd [ENGINEER]/[SENGINEER]/[YENGINEER] Primary=DefuseKit; [BombDisarm] BombDisarm=yes",
        examples: &["ENGINEER", "SENGINEER", "YENGINEER"],
    },
    MechanicRow {
        mechanic: Mechanic::MakesDisguise,
        source: "rulesmd [SPY] Primary=MakeupKit; [Snapshot] MakesDisguise=yes; spy disguise path already owns the action",
        examples: &["SPY"],
    },
    MechanicRow {
        mechanic: Mechanic::LimboLaunch,
        source: "rulesmd [DroneJump]/[BadTeeth]/[GoodTeeth]/[SquidGrab] LimboLaunch=yes; attack action already owns launch",
        examples: &["DRON", "DOG", "ADOG", "SQD"],
    },
    MechanicRow {
        mechanic: Mechanic::Sensors,
        source: "rulesmd DEST/DLPH/SUB/SQD/BSUB/CDEST/NAPSIS SensorsSight=7..15; sensor escort preserves the revealed radius",
        examples: &["DEST", "DLPH", "SUB", "SQD", "BSUB", "CDEST", "NAPSIS"],
    },
];

/// Rule-derived support predicate. This is the gate used by execution.
pub fn supports(facts: &TypeFacts, mechanic: Mechanic) -> bool {
    match mechanic {
        Mechanic::Airstrike => facts.airstrike,
        Mechanic::Drain => facts.drain,
        Mechanic::ElectricAssault => facts.electric_assault,
        Mechanic::Deploy => facts.deployer && facts.deployed_fire,
        Mechanic::BombDisarm => facts.bomb_disarm,
        Mechanic::MakesDisguise => facts.makes_disguise,
        Mechanic::LimboLaunch => facts.limbo_launch,
        Mechanic::Sensors => facts.sensors_sight > 0,
    }
}

/// Validate every stock example present in a compiled book against its rule
/// facts. Unknown codes are skipped because synthetic fixture books may omit
/// unrelated stock types; a known code with a conflicting fact fails.
#[cfg(test)]
pub fn validates(book: &Book) -> bool {
    MECHANICS.iter().all(|row| {
        row.examples
            .iter()
            .all(|code| !book.known(code) || supports(book.facts(code), row.mechanic))
    })
}

/// Iterate mechanics in the documented handler order.
pub fn enabled(facts: &TypeFacts) -> impl Iterator<Item = Mechanic> + '_ {
    MECHANICS
        .iter()
        .map(|row| row.mechanic)
        .filter(move |mechanic| supports(facts, *mechanic))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    CrewCarrier,
    HeavyTransport,
    OpenTopCarrier,
}

#[allow(dead_code)]
pub struct GroupRow {
    pub group: Group,
    pub source: &'static str,
    pub codes: &'static [&'static str],
}

/// Knowledge rows used where code lists previously stood alone. The first
/// choice is always a rule-derived fact; the examples only document and test
/// which stock codes agree with it.
pub const GROUPS: &[GroupRow] = &[
    GroupRow {
        group: Group::CrewCarrier,
        source: "rulesmd FV Gunner=yes, BFRT OpenTopped=yes; HTK Passengers=5; research/human/GARRISON.md",
        codes: &["FV", "HTK", "BFRT"],
    },
    GroupRow {
        group: Group::HeavyTransport,
        source: "OBJECTS.md BFRT OpenTopped=yes with Passengers=5; ferry cargo priority",
        codes: &["BFRT", "FV", "HTK"],
    },
    GroupRow {
        group: Group::OpenTopCarrier,
        source: "rulesmd [BFRT] OpenTopped=yes Passengers=5; crew rating request uses open-topped carriers",
        codes: &["BFRT"],
    },
];

pub fn group(facts: &TypeFacts, group: Group) -> bool {
    match group {
        Group::CrewCarrier => facts.is_crew_carrier,
        Group::HeavyTransport => facts.is_transport && facts.is_crew_carrier,
        Group::OpenTopCarrier => facts.open_top && facts.is_transport,
    }
}

pub fn group_codes(group: Group) -> &'static [&'static str] {
    GROUPS
        .iter()
        .find(|row| row.group == group)
        .map_or(&[], |row| row.codes)
}

#[allow(dead_code)]
pub struct CrewRow {
    pub code: &'static str,
    pub priority: i32,
    pub source: &'static str,
}

/// Crew selection order for gunner/open-topped carriers. Rule facts still
/// determine whether a rider is armed in a particular vehicle slot.
pub const CREW_PRIORITY: &[CrewRow] = &[
    CrewRow {
        code: "GGI",
        priority: 100,
        source: "rulesmd GGI missile launcher in BFRT/FV",
    },
    CrewRow {
        code: "CLEG",
        priority: 95,
        source: "rulesmd CLEG temporal/neutron rider",
    },
    CrewRow {
        code: "DESO",
        priority: 90,
        source: "research/rules/INTERACTIONS.md BFRT rider",
    },
    CrewRow {
        code: "SHK",
        priority: 85,
        source: "rulesmd SHK ElectricBolt/AssaultBolt rider",
    },
    CrewRow {
        code: "YURI",
        priority: 82,
        source: "rulesmd YURI mind-control rider",
    },
    CrewRow {
        code: "YURIPR",
        priority: 82,
        source: "rulesmd YURIPR mind-control rider",
    },
    CrewRow {
        code: "TANY",
        priority: 78,
        source: "research/human/GARRISON.md special combat rider",
    },
    CrewRow {
        code: "BORIS",
        priority: 78,
        source: "research/human/GARRISON.md special combat rider",
    },
    CrewRow {
        code: "GHOST",
        priority: 78,
        source: "research/human/GARRISON.md special combat rider",
    },
    CrewRow {
        code: "SNIPE",
        priority: 78,
        source: "research/human/GARRISON.md special combat rider",
    },
    CrewRow {
        code: "VIRUS",
        priority: 78,
        source: "research/human/GARRISON.md special combat rider",
    },
    CrewRow {
        code: "FLAKT",
        priority: 72,
        source: "rulesmd FLAKT rider",
    },
    CrewRow {
        code: "INIT",
        priority: 70,
        source: "rulesmd INIT rider",
    },
    CrewRow {
        code: "E1",
        priority: 68,
        source: "rulesmd E1 rider",
    },
    CrewRow {
        code: "E2",
        priority: 62,
        source: "rulesmd E2 rider",
    },
];

pub fn crew_priority(code: &str) -> Option<i32> {
    CREW_PRIORITY
        .iter()
        .find(|row| row.code == code)
        .map(|row| row.priority)
}

#[cfg(test)]
pub fn validates_groups(book: &Book) -> bool {
    GROUPS.iter().all(|row| {
        row.codes
            .iter()
            .all(|code| !book.known(code) || group(book.facts(code), row.group))
    })
}

/// Curated combat/strategy code sets formerly listed in `economy.rs`.
pub const TANK_CODES: &[&str] = &["HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "MGTK", "APOC"];
pub const SCOUT_CODES: &[&str] = &["ADOG", "DOG"];
pub const TECH_CODES: &[&str] = &[
    "CAOILD", "CAAIRP", "CAPOWR", "CAMACH", "CATHOSP", "CAHOSP", "CAOUTP", "CASLAB",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeSet {
    Tanks,
    Scouts,
    Tech,
    /// Development counters scored by `grand::development`.
    Counters,
    /// Counter candidates checked for a tech unlock without SCHP/DESO.
    Unlocks,
    /// Generic army tally in `tactics::march`.
    Army,
    /// Aircraft-producing pads (`airsea::DECK`).
    SeaDeck,
    /// Naval yards (`airsea::PORT`).
    SeaPort,
    /// Land-based aircraft (`airsea::PLANES`).
    SeaPlanes,
    /// Amphibious hovercraft transports (`airsea::TRANSPORT`).
    SeaTransport,
    /// Surface and submarine combat fleet (`airsea::FLEET`).
    SeaFleet,
    /// Mobile anti-air screen (`airsea::AA`).
    SeaAntiAir,
    /// Heavy air raid pick order (`airsea` DISK/ZEP/JUMPJET).
    SeaAirRaid,
    /// Visible enemy air threats (`airsea` JUMPJET/DISK/SCHP).
    SeaAirThreat,
    /// Escort anti-air ships (`airsea` AEGIS/HYD).
    SeaEscort,
    /// Submarine/destroyer screen (`airsea` DEST/SUB/BSUB).
    SeaScreen,
    /// Capital ship pick order (`airsea` CARRIER/DRED/BSUB).
    SeaCapital,
    /// Capital ship count group (`airsea` DEST/SUB/BSUB/CARRIER/DRED).
    SeaWarships,
    /// Sortie candidate types (`airsea` assign).
    SeaSortie,
    /// Heavy air attackers for siege-shift strikes.
    HeavyAir,
    /// High-priority ferry cargo (`airsea/ferry` SREF/TELE).
    FerryArmor,
    /// Medium-priority ferry cargo (`airsea/ferry` FV/HTK/YTNK/V3/MIND).
    FerrySupport,
    /// Technology-aware squadron bombers.
    TechBombers,
    /// Air units counted as own air power by `strategic::technology`.
    TechAir,
    /// Unit excluded from the Scout pursuit role.
    ScoutExclude,
    /// Demolition riders used by `skills::rides` (IVAN/TERROR/DTRUCK).
    Bomb,
    /// Marksman riders used by `skills::rides` (SNIPE/GHOST/TANY/BORIS/VIRUS).
    Marksman,
    /// Repair-mode IFV code checked by `skills` crew and field repair.
    Ifv,
    /// Stock special unlock offers recorded by the private ledger.
    LedgerUnlocks,
    /// Stock spy code fallback where a profile lacks the spy cell.
    Spy,
    /// Yuri initiate garrison code checked by `shelters`.
    Init,
    /// Private ledger watch-contact codes (SPY/SHAD/PDPLANE/GHOST/TANY/BORA).
    WatchContacts,
    /// Private ledger sentry/guard codes (DOG/ADOG/FLAKT/HTK/FV).
    Sentries,
    /// Tracked carriers beyond the rule-derived crew carriers in `ledger`.
    TrackedCarriers,
    /// Main battle tanks recorded individually by `ledger`.
    MainTanks,
    /// Projectile launch codes checked when no spawn table entry exists.
    Projectiles,
    /// Stock paradrop cargo plane code (PDPLANE).
    Paradrop,
    /// Airborne transport code beyond the aircraft category (`watch/rear` SHAD).
    AirTransport,
    /// Non-combat air frames excluded from `intercept` air alarms.
    NonCombatAir,
    /// Armor correspondence codes in `tracking/motion` beyond `TANK_CODES`.
    MotionArmor,
    /// Chrono-free drop armor pair in `support/chrono` (same codes as ferry).
    ChronoArmor,
    /// Rear anti-air candidate codes in `watch/rear` pick order.
    RearAntiAir,
    /// Rear local-response infantry/vehicle codes in `watch/rear`.
    RearResponders,
    /// Opponent technology evidence contacts in `watch/sentries`.
    TechContact,
    /// Mutant infantry code confirmed in `support/mutation`.
    Brute,
    /// Structures that veto a yard sale in `investment`.
    NoSale,
    /// Purchase review line pick order in `exchange/procurement`.
    ProcurementLine,
    /// Specialty purchase codes in `exchange/procurement`.
    ProcurementSpecial,
    /// Own units summed as a timing spike in `operations`.
    TimingSpike,
    /// Stock basic infantry family order used by `capacity`.
    BasicInfantry,
    /// Base defense placement candidates in `extension` order.
    ExtensionDefense,
    /// Superweapon building codes used by `strategic` and `operations`.
    Superweapons,
    /// Economy power candidates including the Soviet nuclear reactor.
    EconomyPower,
}

#[allow(dead_code)]
pub struct CodeSetRow {
    pub set: CodeSet,
    pub source: &'static str,
    pub codes: &'static [&'static str],
}

pub const COUNTER_CODES: &[&str] = &[
    "FV", "JUMPJET", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC", "TELE", "MIND", "DISK", "ZEP",
    "SCHP", "DESO", "DTRUCK", "V3", "BFRT", "CARRIER", "DRED",
];
pub const UNLOCK_CODES: &[&str] = &[
    "FV", "JUMPJET", "HARV", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC", "TELE", "MIND",
    "DISK", "ZEP", "DTRUCK", "V3", "BFRT", "CARRIER", "DRED",
];
pub const ARMY_CODES: &[&str] = &["SREF", "YTNK", "DISK"];
pub const DECK_CODES: &[&str] = &["AMRADR", "GAAIRC"];
pub const PORT_CODES: &[&str] = &["GAYARD", "NAYARD", "YAYARD"];
pub const PLANE_CODES: &[&str] = &["BEAG", "ORCA"];
pub const TRANSPORT_CODES: &[&str] = &["LCRF", "SAPC", "YHVR"];
pub const FLEET_CODES: &[&str] = &[
    "DEST", "AEGIS", "DLPH", "CARRIER", "SUB", "HYD", "SQD", "DRED", "BSUB",
];
pub const ANTI_AIR_CODES: &[&str] = &["FV", "HTK", "YTNK", "GGI", "FLAKT"];
pub const AIR_RAID_CODES: &[&str] = &["DISK", "ZEP", "JUMPJET"];
pub const AIR_THREAT_CODES: &[&str] = &["JUMPJET", "DISK", "SCHP"];
pub const SEA_ESCORT_CODES: &[&str] = &["AEGIS", "HYD"];
pub const SEA_SCREEN_CODES: &[&str] = &["DEST", "SUB", "BSUB"];
pub const SEA_CAPITAL_CODES: &[&str] = &["CARRIER", "DRED", "BSUB"];
pub const SEA_WARSHIPS_CODES: &[&str] = &["DEST", "SUB", "BSUB", "CARRIER", "DRED"];
pub const SEA_SORTIE_CODES: &[&str] = &["BEAG", "ORCA", "JUMPJET", "DISK", "ZEP"];
pub const HEAVY_AIR_CODES: &[&str] = &["ZEP", "DISK"];
pub const FERRY_ARMOR_CODES: &[&str] = &["SREF", "TELE"];
pub const FERRY_SUPPORT_CODES: &[&str] = &["FV", "HTK", "YTNK", "V3", "MIND"];
pub const BOMBER_CODES: &[&str] = &["BEAG", "ORCA"];
pub const TECH_AIR_CODES: &[&str] = &["ZEP", "DISK", "JUMPJET", "CARRIER"];
pub const SCOUT_EXCLUDE_CODES: &[&str] = &["MGTK"];
pub const BOMB_CODES: &[&str] = &["IVAN", "TERROR", "DTRUCK"];
pub const MARKSMAN_CODES: &[&str] = &["SNIPE", "GHOST", "TANY", "BORIS", "VIRUS"];
pub const IFV_CODES: &[&str] = &["FV"];
pub const LEDGER_UNLOCK_CODES: &[&str] = &["CCOMAND", "PTROOP", "CIVAN"];
pub const SPY_CODES: &[&str] = &["SPY"];
pub const INIT_CODES: &[&str] = &["INIT"];
pub const WATCH_CONTACT_CODES: &[&str] = &["SPY", "SHAD", "PDPLANE", "GHOST", "TANY", "BORA"];
pub const SENTRY_CODES: &[&str] = &["DOG", "ADOG", "FLAKT", "HTK", "FV"];
pub const TRACKED_CARRIER_CODES: &[&str] = &["HARV", "CMIN", "SMCV", "AMCV", "PCV", "MTNK", "HTNK"];
pub const MAIN_TANK_CODES: &[&str] = &["MTNK", "HTNK"];
pub const PROJECTILE_CODES: &[&str] = &["V3ROCKET", "DMISL", "CMISL"];
pub const AIR_TRANSPORT_CODES: &[&str] = &["SHAD"];
pub const NONCOMBAT_AIR_CODES: &[&str] = &["PDPLANE", "SPYP"];
pub const MOTION_ARMOR_CODES: &[&str] = &["SREF", "TELE", "YTNK", "MIND", "FV", "HTK", "BFRT"];
pub const REAR_ANTI_AIR_CODES: &[&str] =
    &["FLAKT", "FV", "YTNK", "HTK", "NASAM", "NAFLAK", "YAGGUN"];
pub const REAR_RESPONDER_CODES: &[&str] = &["E1", "E2", "INIT", "FLAKT", "FV", "YTNK", "HTK"];
pub const TECH_CONTACT_CODES: &[&str] = &["SPY", "GATECH"];
pub const BRUTE_CODES: &[&str] = &["BRUTE"];
pub const NO_SALE_CODES: &[&str] = &["NAINDP", "CATECH01"];
pub const PROCUREMENT_LINE_CODES: &[&str] =
    &["MTNK", "HTNK", "LTNK", "APOC", "MGTK", "TTNK", "TNKD"];
pub const PROCUREMENT_SPECIAL_CODES: &[&str] = &[
    "V3", "DRED", "CARRIER", "BSUB", "SQD", "DRON", "TELE", "MIND", "YURI", "YURIPR", "PTROOP",
    "SREF", "DISK", "CLEG", "CAOS", "DTRUCK", "SHK", "IVAN", "CIVAN", "TERROR", "DESO", "JUMPJET",
    "VIRUS", "SNIPE", "BORIS", "TANY", "GHOST", "CCOMAND",
];
pub const TIMING_SPIKE_CODES: &[&str] = &["SREF", "APOC", "MGTK", "TELE", "BEAG", "ZEP"];
pub const BASIC_INFANTRY_CODES: &[&str] = &["E1", "E2", "INIT"];
pub const EXTENSION_DEFENSE_CODES: &[&str] =
    &["GAPILL", "NALASR", "YAGGUN", "TESLA", "ATESLA", "GTGCAN"];
pub const SUPERWEAPON_CODES: &[&str] =
    &["NAMISL", "NAIRON", "GAWEAT", "GACSPH", "YAPPET", "YAGNTC"];
pub const ECONOMY_POWER_CODES: &[&str] = &["GAPOWR", "NAPOWR", "YAPOWR", "NANRCT"];
pub const PARADROP_CODE: &str = "PDPLANE";
pub const PARADROP_CODES: &[&str] = &[PARADROP_CODE];
pub const BRUTE_CODE: &str = "BRUTE";
pub const AIRPORT_CODE: &str = "CAAIRP";

/// Planning candidate sets. They do not grant a build right or target access;
/// catalog kind/role facts remain authoritative for behavior.
pub const CODE_SETS: &[CodeSetRow] = &[
    CodeSetRow {
        set: CodeSet::Tanks,
        source: "research/human/OBJECTS.md vehicle entries; research/human/REVIEW.md base tanks HTNK/MTNK/LTNK; economy.rs combat tank candidates",
        codes: TANK_CODES,
    },
    CodeSetRow {
        set: CodeSet::Scouts,
        source: "rulesmd DOG/ADOG detector infantry; economy::SCOUT scout request list",
        codes: SCOUT_CODES,
    },
    CodeSetRow {
        set: CodeSet::Tech,
        source: "rulesmd capturable tech structures CAOILD/CAAIRP/CAPOWR/CAMACH/CATHOSP/CAHOSP/CAOUTP/CASLAB; research/human/OBJECTS.md",
        codes: TECH_CODES,
    },
    CodeSetRow {
        set: CodeSet::Counters,
        source: "grand/development.rs COUNTERS counter-candidate list",
        codes: COUNTER_CODES,
    },
    CodeSetRow {
        set: CodeSet::Unlocks,
        source: "grand/development.rs tech unlock candidate list (includes HARV, excludes SCHP/DESO)",
        codes: UNLOCK_CODES,
    },
    CodeSetRow {
        set: CodeSet::Army,
        source: "tactics.rs march army count alongside TANK",
        codes: ARMY_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaDeck,
        source: "airsea.rs DECK; rulesmd GAAIRC/AMRADR aircraft pads (same set as AIRFIELD_CODES in reverse order)",
        codes: DECK_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaPort,
        source: "airsea.rs PORT; rulesmd GAYARD/NAYARD/YAYARD naval yards; investment/coast.rs PORT",
        codes: PORT_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaPlanes,
        source: "airsea.rs PLANES; research/human/OBJECTS.md BEAG/ORCA aircraft",
        codes: PLANE_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaTransport,
        source: "airsea.rs TRANSPORT; rulesmd LCRF/SAPC/YHVR amphibious transports",
        codes: TRANSPORT_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaFleet,
        source: "airsea.rs FLEET combat ships; excludes hovercraft transports",
        codes: FLEET_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaAntiAir,
        source: "airsea.rs AA mobile anti-air screen pick order",
        codes: ANTI_AIR_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaAirRaid,
        source: "airsea.rs needs heavy air raid pick order DISK/ZEP/JUMPJET",
        codes: AIR_RAID_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaAirThreat,
        source: "airsea.rs enemy_air visible air threat codes",
        codes: AIR_THREAT_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaEscort,
        source: "airsea.rs sky escort anti-air ship pick order AEGIS/HYD",
        codes: SEA_ESCORT_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaScreen,
        source: "airsea.rs sea screen count and pick order DEST/SUB/BSUB",
        codes: SEA_SCREEN_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaCapital,
        source: "airsea.rs capital ship pick order CARRIER/DRED/BSUB; also naval launcher set",
        codes: SEA_CAPITAL_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaWarships,
        source: "airsea.rs amphibious ship cap count DEST/SUB/BSUB/CARRIER/DRED",
        codes: SEA_WARSHIPS_CODES,
    },
    CodeSetRow {
        set: CodeSet::SeaSortie,
        source: "airsea.rs sortie assign candidate types",
        codes: SEA_SORTIE_CODES,
    },
    CodeSetRow {
        set: CodeSet::HeavyAir,
        source: "airsea.rs siege-shift heavy air ZEP/DISK",
        codes: HEAVY_AIR_CODES,
    },
    CodeSetRow {
        set: CodeSet::FerryArmor,
        source: "airsea/ferry.rs high-priority cargo SREF/TELE",
        codes: FERRY_ARMOR_CODES,
    },
    CodeSetRow {
        set: CodeSet::FerrySupport,
        source: "airsea/ferry.rs medium-priority cargo FV/HTK/YTNK/V3/MIND",
        codes: FERRY_SUPPORT_CODES,
    },
    CodeSetRow {
        set: CodeSet::TechBombers,
        source: "strategic/technology.rs bomber count and premium BEAG/ORCA",
        codes: BOMBER_CODES,
    },
    CodeSetRow {
        set: CodeSet::TechAir,
        source: "strategic/technology.rs own air power count ZEP/DISK/JUMPJET/CARRIER",
        codes: TECH_AIR_CODES,
    },
    CodeSetRow {
        set: CodeSet::ScoutExclude,
        source: "fronts.rs scout pursuit exclusion MGTK (Mirage Tank)",
        codes: SCOUT_EXCLUDE_CODES,
    },
    CodeSetRow {
        set: CodeSet::Bomb,
        source: "skills.rs bomb riders IVAN/TERROR/DTRUCK; rulesmd suicide/demolition infantry and vehicle",
        codes: BOMB_CODES,
    },
    CodeSetRow {
        set: CodeSet::Marksman,
        source: "skills.rs marksman riders SNIPE/GHOST/TANY/BORIS/VIRUS; research/human/GARRISON.md",
        codes: MARKSMAN_CODES,
    },
    CodeSetRow {
        set: CodeSet::Ifv,
        source: "skills.rs empty IFV and engineer repair-transfer vehicle FV; rulesmd [FV] Gunner=yes",
        codes: IFV_CODES,
    },
    CodeSetRow {
        set: CodeSet::LedgerUnlocks,
        source: "ledger.rs unlocked produce offers CCOMAND/PTROOP/CIVAN; research/human/OBJECTS.md stolen-tech commandos",
        codes: LEDGER_UNLOCK_CODES,
    },
    CodeSetRow {
        set: CodeSet::Spy,
        source: "rulesmd [SPY] Agent=yes Infiltrate=yes; stealth route and detector fallback",
        codes: SPY_CODES,
    },
    CodeSetRow {
        set: CodeSet::Init,
        source: "rulesmd [INIT] Yuri initiate; shelters.rs home-garrison origin check; FACTORY_PRODUCTS YABRCK archetype",
        codes: INIT_CODES,
    },
    CodeSetRow {
        set: CodeSet::WatchContacts,
        source: "ledger.rs interesting contacts SPY/SHAD/PDPLANE/GHOST/TANY/BORA",
        codes: WATCH_CONTACT_CODES,
    },
    CodeSetRow {
        set: CodeSet::Sentries,
        source: "ledger.rs sentry/guard snapshot DOG/ADOG/FLAKT/HTK/FV",
        codes: SENTRY_CODES,
    },
    CodeSetRow {
        set: CodeSet::TrackedCarriers,
        source: "ledger.rs carrier tracking HARV/CMIN/SMCV/AMCV/PCV/MTNK/HTNK; MCV, conventional miners and main tanks",
        codes: TRACKED_CARRIER_CODES,
    },
    CodeSetRow {
        set: CodeSet::MainTanks,
        source: "ledger.rs individually tracked main battle tanks MTNK/HTNK; research/human/REVIEW.md base tanks",
        codes: MAIN_TANK_CODES,
    },
    CodeSetRow {
        set: CodeSet::Projectiles,
        source: "ledger.rs launch snapshot fallback V3ROCKET/DMISL/CMISL when Book::spawn has no entry",
        codes: PROJECTILE_CODES,
    },
    CodeSetRow {
        set: CodeSet::Paradrop,
        source: "rulesmd [PDPLANE] paradrop aircraft; support/airdrop.rs and watch/rear.rs checks",
        codes: PARADROP_CODES,
    },
    CodeSetRow {
        set: CodeSet::AirTransport,
        source: "research/human/OBJECTS.md SHAD Nighthawk Passengers=5; watch/rear.rs airborne transport check",
        codes: AIR_TRANSPORT_CODES,
    },
    CodeSetRow {
        set: CodeSet::NonCombatAir,
        source: "intercept.rs air alarm excludes paradrop PDPLANE and spy plane SPYP",
        codes: NONCOMBAT_AIR_CODES,
    },
    CodeSetRow {
        set: CodeSet::MotionArmor,
        source: "tracking/motion.rs armor correspondence SREF/TELE/YTNK/MIND/FV/HTK/BFRT",
        codes: MOTION_ARMOR_CODES,
    },
    CodeSetRow {
        set: CodeSet::ChronoArmor,
        source: "support/chrono.rs chrono-free drop armor SREF/TELE (same pair as ferry armor)",
        codes: FERRY_ARMOR_CODES,
    },
    CodeSetRow {
        set: CodeSet::RearAntiAir,
        source: "watch/rear.rs air coverage response pick order FLAKT/FV/YTNK/HTK/NASAM/NAFLAK/YAGGUN",
        codes: REAR_ANTI_AIR_CODES,
    },
    CodeSetRow {
        set: CodeSet::RearResponders,
        source: "watch/rear.rs local infantry response E1/E2/INIT/FLAKT/FV/YTNK/HTK",
        codes: REAR_RESPONDER_CODES,
    },
    CodeSetRow {
        set: CodeSet::TechContact,
        source: "watch/sentries.rs opponent technology evidence SPY/GATECH",
        codes: TECH_CONTACT_CODES,
    },
    CodeSetRow {
        set: CodeSet::Brute,
        source: "rulesmd Mutation AnimToInfantry=BRUTE; support/mutation.rs mutant confirmation code",
        codes: BRUTE_CODES,
    },
    CodeSetRow {
        set: CodeSet::NoSale,
        source: "investment.rs consider_sale veto structures NAINDP/CATECH01; research/rules/SERVICES.md Industrial Plant",
        codes: NO_SALE_CODES,
    },
    CodeSetRow {
        set: CodeSet::ProcurementLine,
        source: "exchange/procurement.rs LINE review order MTNK/HTNK/LTNK/APOC/MGTK/TTNK/TNKD; same members as TANK_CODES",
        codes: PROCUREMENT_LINE_CODES,
    },
    CodeSetRow {
        set: CodeSet::ProcurementSpecial,
        source: "exchange/procurement.rs SPECIAL specialty purchase codes; research/human/PURCHASE.md",
        codes: PROCUREMENT_SPECIAL_CODES,
    },
    CodeSetRow {
        set: CodeSet::TimingSpike,
        source: "operations.rs timing own spike units SREF/APOC/MGTK/TELE/BEAG/ZEP",
        codes: TIMING_SPIKE_CODES,
    },
    CodeSetRow {
        set: CodeSet::BasicInfantry,
        source: "capacity.rs basic infantry family order E1/E2/INIT; FACTORY_PRODUCTS barracks archetypes",
        codes: BASIC_INFANTRY_CODES,
    },
    CodeSetRow {
        set: CodeSet::ExtensionDefense,
        source: "extension.rs base defense placement candidates GAPILL/NALASR/YAGGUN/TESLA/ATESLA/GTGCAN",
        codes: EXTENSION_DEFENSE_CODES,
    },
    CodeSetRow {
        set: CodeSet::Superweapons,
        source: "strategic.rs SUPER superweapon building roster NAMISL/NAIRON/GAWEAT/GACSPH/YAPPET/YAGNTC",
        codes: SUPERWEAPON_CODES,
    },
    CodeSetRow {
        set: CodeSet::EconomyPower,
        source: "economy.rs POWER candidates GAPOWR/NAPOWR/YAPOWR plus NANRCT nuclear reactor",
        codes: ECONOMY_POWER_CODES,
    },
];

pub fn code_set(set: CodeSet) -> &'static [&'static str] {
    CODE_SETS
        .iter()
        .find(|row| row.set == set)
        .map_or(&[], |row| row.codes)
}

pub fn contains_code(set: CodeSet, code: &str) -> bool {
    code_set(set).contains(&code)
}

/// Paradrop plane or spawned projectile excluded from purchase/target value.
pub fn transient(code: &str) -> bool {
    code == PARADROP_CODE || contains_code(CodeSet::Projectiles, code)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostureUnit {
    Ggi,
    Rifle,
    Deso,
}

#[allow(dead_code)]
pub struct PostureRow {
    pub code: &'static str,
    pub unit: PostureUnit,
    pub source: &'static str,
}

/// Deployable infantry whose field-fire stance is managed by `posture.rs`.
pub const POSTURE_UNITS: &[PostureRow] = &[
    PostureRow {
        code: "GGI",
        unit: PostureUnit::Ggi,
        source: "rulesmd [GGI] Deployer=yes; posture.rs anti-air/vehicle stance",
    },
    PostureRow {
        code: "E1",
        unit: PostureUnit::Rifle,
        source: "rulesmd [E1] Deployer=yes; posture.rs range/reload stance",
    },
    PostureRow {
        code: "DESO",
        unit: PostureUnit::Deso,
        source: "rulesmd [DESO] Deployer=yes radiation field; posture.rs area stance",
    },
];

pub fn posture_unit(code: &str) -> Option<PostureUnit> {
    POSTURE_UNITS
        .iter()
        .find(|row| row.code == code)
        .map(|row| row.unit)
}

#[cfg(test)]
pub fn validates_posture(book: &Book) -> bool {
    POSTURE_UNITS.iter().all(|row| {
        let unique = POSTURE_UNITS
            .iter()
            .filter(|other| other.code == row.code)
            .count()
            == 1;
        let fits = !book.known(row.code) || {
            let f = book.facts(row.code);
            f.deployer && f.deployed_fire
        };
        unique && fits
    })
}

#[cfg(test)]
fn set_supports(facts: &TypeFacts, set: CodeSet) -> bool {
    match set {
        CodeSet::Tanks => facts.lane == Lane::Vehicle && !facts.is_building,
        CodeSet::Scouts => facts.lane == Lane::Infantry,
        CodeSet::Tech => facts.is_building && facts.is_capturable,
        CodeSet::Counters
        | CodeSet::Unlocks
        | CodeSet::Army
        | CodeSet::Bomb
        | CodeSet::Marksman
        | CodeSet::Ifv
        | CodeSet::LedgerUnlocks
        | CodeSet::Spy
        | CodeSet::Init
        | CodeSet::WatchContacts
        | CodeSet::Sentries
        | CodeSet::TrackedCarriers
        | CodeSet::MainTanks
        | CodeSet::Projectiles
        | CodeSet::Paradrop
        | CodeSet::NonCombatAir
        | CodeSet::MotionArmor
        | CodeSet::ChronoArmor
        | CodeSet::ProcurementLine
        | CodeSet::ProcurementSpecial
        | CodeSet::TimingSpike
        | CodeSet::BasicInfantry
        | CodeSet::SeaAntiAir
        | CodeSet::SeaAirRaid
        | CodeSet::SeaAirThreat
        | CodeSet::SeaSortie
        | CodeSet::HeavyAir
        | CodeSet::FerryArmor
        | CodeSet::FerrySupport
        | CodeSet::TechAir
        | CodeSet::ScoutExclude => !facts.is_building,
        CodeSet::SeaDeck => facts.is_building && facts.produces == Lane::Aircraft,
        CodeSet::SeaPort => facts.kind == Kind::Dock,
        CodeSet::SeaPlanes | CodeSet::TechBombers => {
            facts.lane == Lane::Aircraft || facts.role == Role::Aircraft
        }
        CodeSet::SeaTransport | CodeSet::AirTransport => {
            facts.is_transport || facts.role == Role::Transport
        }
        CodeSet::SeaFleet
        | CodeSet::SeaEscort
        | CodeSet::SeaScreen
        | CodeSet::SeaCapital
        | CodeSet::SeaWarships => facts.lane == Lane::Naval || facts.role == Role::Naval,
        CodeSet::RearAntiAir => !facts.is_building || facts.is_aa || facts.is_defense,
        CodeSet::RearResponders => !facts.is_building,
        CodeSet::TechContact => {
            if facts.is_building {
                facts.kind == Kind::Lab
            } else {
                facts.role == Role::Spy
            }
        }
        CodeSet::Brute => !facts.is_building && facts.lane == Lane::Infantry,
        CodeSet::NoSale => facts.is_building,
        CodeSet::ExtensionDefense => facts.is_building && (facts.is_defense || facts.is_aa),
        CodeSet::Superweapons => facts.kind == Kind::Superweapon,
        CodeSet::EconomyPower => facts.kind == Kind::Power,
    }
}

#[cfg(test)]
pub fn validates_sets(book: &Book) -> bool {
    CODE_SETS.iter().all(|row| {
        row.codes
            .iter()
            .all(|code| !book.known(code) || set_supports(book.facts(code), row.set))
    })
}

/// Generic refinery unloading pad offset from the building origin.
pub const GENERIC_PAD: (i32, i32) = (3, 1);

#[allow(dead_code)]
pub struct DockRow {
    pub code: &'static str,
    pub pad: (i32, i32),
    pub source: &'static str,
}

/// Retail dock geometry: the generic refinery unload point sits three cells
/// east and one south of the origin; the 2x2 Yuri slave mine unloads at its
/// own origin.
pub const DOCKS: &[DockRow] = &[DockRow {
    code: "YAREFN",
    pad: (0, 0),
    source: "research/human/CONTROL.md GAREFN/NAREFN 4x3 and YAREFN 2x2; research/rules/YARD.md; economy.rs unloading_pad",
}];

/// Code-row dock lookup. With loaded rules a row only applies when the code is
/// a known refinery; modded or renamed types fall back to the generic offset.
pub fn unloading_pad(book: &Book, code: &str, at: Cell) -> Cell {
    let offset = DOCKS
        .iter()
        .find(|row| row.code == code)
        .filter(|_| {
            !book.catalog().rules_loaded() || book.known(code) && book.kind(code) == Kind::Refinery
        })
        .map_or(GENERIC_PAD, |row| row.pad);
    Cell(at.0 + offset.0, at.1 + offset.1)
}

/// Stock-only dock prior for callers without a compiled book.
pub fn unloading_pad_stock(code: &str, at: Cell) -> Cell {
    let offset = DOCKS
        .iter()
        .find(|row| row.code == code)
        .map_or(GENERIC_PAD, |row| row.pad);
    Cell(at.0 + offset.0, at.1 + offset.1)
}

#[cfg(test)]
pub fn validates_docks(book: &Book) -> bool {
    DOCKS
        .iter()
        .all(|row| !book.known(row.code) || book.kind(row.code) == Kind::Refinery)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureClass {
    Building,
    Unit,
}

#[allow(dead_code)]
pub struct CountrySignatureRow {
    pub country: &'static str,
    pub signature: &'static str,
    pub class: SignatureClass,
    pub source: &'static str,
}

/// Country signature units/buildings. Protocol house names stay in
/// `campaign::Country::read`; this table keys the stable country names.
pub const COUNTRY_SIGNATURES: &[CountrySignatureRow] = &[
    CountrySignatureRow {
        country: "America",
        signature: "AMRADR",
        class: SignatureClass::Building,
        source: "research/human/OPENINGS.md 美国空指为 AMRADR; campaign.rs country signature roster",
    },
    CountrySignatureRow {
        country: "Korea",
        signature: "BEAG",
        class: SignatureClass::Unit,
        source: "research/human/OPENINGS.md; research/human/OBJECTS.md BEAG; campaign.rs",
    },
    CountrySignatureRow {
        country: "France",
        signature: "GTGCAN",
        class: SignatureClass::Building,
        source: "research/human/OBJECTS.md Grand Cannon; campaign.rs country signature roster",
    },
    CountrySignatureRow {
        country: "Germany",
        signature: "TNKD",
        class: SignatureClass::Unit,
        source: "research/human/OPENINGS.md; campaign.rs country signature roster",
    },
    CountrySignatureRow {
        country: "Britain",
        signature: "SNIPE",
        class: SignatureClass::Unit,
        source: "research/human/FORUM_NOTES.md SNIPE prerequisites; campaign.rs",
    },
    CountrySignatureRow {
        country: "Libya",
        signature: "DTRUCK",
        class: SignatureClass::Unit,
        source: "economic/demolition vehicle roster; research/human/OBJECTS.md DTRUCK; campaign.rs",
    },
    CountrySignatureRow {
        country: "Iraq",
        signature: "DESO",
        class: SignatureClass::Unit,
        source: "research/human/FORUM_NOTES.md DESO; research/human/OBJECTS.md; campaign.rs",
    },
    CountrySignatureRow {
        country: "Cuba",
        signature: "TERROR",
        class: SignatureClass::Unit,
        source: "campaign.rs country signature roster; research/human/BRUTAL.md infantry branches",
    },
    CountrySignatureRow {
        country: "Russia",
        signature: "TTNK",
        class: SignatureClass::Unit,
        source: "research/human/OPENINGS.md; campaign.rs country signature roster",
    },
    CountrySignatureRow {
        country: "Yuri",
        signature: "YURI",
        class: SignatureClass::Unit,
        source: "rulesmd YURI mind-control infantry; campaign.rs country signature roster",
    },
];

pub fn country_signature(country: &str) -> Option<&'static str> {
    COUNTRY_SIGNATURES
        .iter()
        .find(|row| row.country == country)
        .map(|row| row.signature)
}

#[cfg(test)]
pub fn validates_countries(book: &Book) -> bool {
    COUNTRY_SIGNATURES.iter().all(|row| {
        let unique_country = COUNTRY_SIGNATURES
            .iter()
            .filter(|other| other.country == row.country)
            .count()
            == 1;
        let unique_signature = COUNTRY_SIGNATURES
            .iter()
            .filter(|other| other.signature == row.signature)
            .count()
            == 1;
        let class_ok = !book.known(row.signature)
            || match row.class {
                SignatureClass::Building => book.facts(row.signature).is_building,
                SignatureClass::Unit => !book.facts(row.signature).is_building,
            };
        unique_country && unique_signature && class_ok
    })
}

#[allow(dead_code)]
pub struct FactoryProductRow {
    pub lane: &'static str,
    pub factory: Option<&'static str>,
    pub product: &'static str,
    pub source: &'static str,
}

/// Representative enemy product for a counted production lane and factory.
/// Specific rows precede lane defaults so lookup preserves the old match order.
pub const FACTORY_PRODUCTS: &[FactoryProductRow] = &[
    FactoryProductRow {
        lane: "vehicle",
        factory: Some("NAWEAP"),
        product: "HTNK",
        source: "memory.rs enemy factory archetype; research/human/MACRO.md HTNK prerequisite NAWEAP",
    },
    FactoryProductRow {
        lane: "vehicle",
        factory: Some("YAWEAP"),
        product: "LTNK",
        source: "memory.rs enemy factory archetype; research/human/MACRO.md LTNK prerequisite YAWEAP",
    },
    FactoryProductRow {
        lane: "vehicle",
        factory: Some("GAWEAP"),
        product: "MTNK",
        source: "combat/siege.rs producer GAWEAP -> MTNK; research/human/FACTORIES.md",
    },
    FactoryProductRow {
        lane: "vehicle",
        factory: None,
        product: "MTNK",
        source: "memory.rs enemy factory archetype fallback; research/human/FACTORIES.md",
    },
    FactoryProductRow {
        lane: "infantry",
        factory: Some("NAHAND"),
        product: "E2",
        source: "memory.rs enemy barracks archetype; research/rules/YARD.md NACNST rows",
    },
    FactoryProductRow {
        lane: "infantry",
        factory: Some("YABRCK"),
        product: "INIT",
        source: "memory.rs enemy barracks archetype; research/human/BRUTAL.md",
    },
    FactoryProductRow {
        lane: "infantry",
        factory: Some("GAPILE"),
        product: "E1",
        source: "combat/siege.rs producer GAPILE -> E1; research/rules/YARD.md GACNST rows",
    },
    FactoryProductRow {
        lane: "infantry",
        factory: None,
        product: "E1",
        source: "memory.rs enemy barracks archetype fallback",
    },
    FactoryProductRow {
        lane: "aircraft",
        factory: None,
        product: "ORCA",
        source: "memory.rs enemy airfield archetype; research/human/OBJECTS.md ORCA Dock=GAAIRC,AMRADR",
    },
];

pub fn factory_product(lane: &str, factory: &str) -> Option<&'static str> {
    FACTORY_PRODUCTS
        .iter()
        .find(|row| row.lane == lane && row.factory.is_none_or(|code| code == factory))
        .map(|row| row.product)
}

/// Named factory row used where a specific producer's output and domain are
/// observed, never for arbitrary unknown factory codes.
pub fn producer(code: &str) -> Option<(&'static str, &'static str, Kind)> {
    FACTORY_PRODUCTS
        .iter()
        .find(|row| row.factory == Some(code))
        .map(|row| {
            let kind = match row.lane {
                "infantry" => Kind::Barracks,
                _ => Kind::Factory,
            };
            (row.product, row.lane, kind)
        })
}

#[cfg(test)]
pub fn validates_factory_products(book: &Book) -> bool {
    FACTORY_PRODUCTS.iter().all(|row| {
        let factory_ok = row.factory.is_none_or(|code| {
            !book.known(code) || book.get(code, "building", 0, None).factory == row.lane
        });
        let product_ok = !book.known(row.product)
            || match row.lane {
                "vehicle" => book.facts(row.product).lane == Lane::Vehicle,
                "infantry" => book.facts(row.product).lane == Lane::Infantry,
                "aircraft" => book.facts(row.product).lane == Lane::Aircraft,
                _ => true,
            };
        factory_ok && product_ok
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faction {
    Alliance,
    Soviet,
    Yuri,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub struct YardLinks {
    pub faction: Faction,
    pub yard: &'static str,
    pub mcv: &'static str,
    pub worker: &'static str,
    pub refinery: &'static str,
    pub factory: &'static str,
    pub barracks: &'static str,
    pub radar: &'static str,
    pub lab: &'static str,
    pub repair: &'static str,
    pub naval: &'static str,
    pub power: &'static str,
    pub tank: &'static str,
    pub source: &'static str,
}

/// Per-faction yard and production links that several macro modules repeated.
/// Catalog kind/role facts remain authoritative; rows are stock examples.
pub const YARD_LINKS: &[YardLinks] = &[
    YardLinks {
        faction: Faction::Alliance,
        yard: "GACNST",
        mcv: "AMCV",
        worker: "CMIN",
        refinery: "GAREFN",
        factory: "GAWEAP",
        barracks: "GAPILE",
        radar: "GAAIRC",
        lab: "GATECH",
        repair: "GADEPT",
        naval: "GAYARD",
        power: "GAPOWR",
        tank: "MTNK",
        source: "research/rules/CONTROL.md 盟军 rows; research/human/OBJECTS.md GAREFN FreeUnit=CMIN; research/rules/YARD.md; strategic::REBUILD",
    },
    YardLinks {
        faction: Faction::Soviet,
        yard: "NACNST",
        mcv: "SMCV",
        worker: "HARV",
        refinery: "NAREFN",
        factory: "NAWEAP",
        barracks: "NAHAND",
        radar: "NARADR",
        lab: "NATECH",
        repair: "NADEPT",
        naval: "NAYARD",
        power: "NAPOWR",
        tank: "HTNK",
        source: "research/rules/CONTROL.md 苏军 rows; research/human/MACRO.md HTNK prerequisite NAWEAP; research/rules/YARD.md; strategic::REBUILD",
    },
    YardLinks {
        faction: Faction::Yuri,
        yard: "YACNST",
        mcv: "PCV",
        worker: "SMIN",
        refinery: "YAREFN",
        factory: "YAWEAP",
        barracks: "YABRCK",
        radar: "NAPSIS",
        lab: "YATECH",
        repair: "YAGRND",
        naval: "YAYARD",
        power: "YAPOWR",
        tank: "LTNK",
        source: "research/rules/CONTROL.md 尤里 rows; research/human/MACRO.md YR SMIN/YAREFN; research/rules/YARD.md; strategic::REBUILD",
    },
];

macro_rules! link_column {
    ($name:ident, $field:ident) => {
        pub const $name: &[&str] = &[
            YARD_LINKS[0].$field,
            YARD_LINKS[1].$field,
            YARD_LINKS[2].$field,
        ];
    };
}
link_column!(YARD_CODES, yard);
link_column!(MCV_CODES, mcv);
link_column!(WORKER_CODES, worker);
link_column!(REFINERY_CODES, refinery);
link_column!(FACTORY_CODES, factory);
link_column!(BARRACKS_CODES, barracks);
link_column!(LAB_CODES, lab);
link_column!(REPAIR_CODES, repair);
link_column!(POWER_CODES, power);
link_column!(FACTION_TANKS, tank);

#[cfg(test)]
pub const NAVAL_YARDS: &[&str] = &[
    YARD_LINKS[0].naval,
    YARD_LINKS[1].naval,
    YARD_LINKS[2].naval,
];

/// Aircraft-producing structures (Alliance and America's signature airfield).
#[cfg(test)]
pub const AIRFIELD_CODES: &[&str] = &["GAAIRC", "AMRADR"];

/// YARD_LINKS rows in the legacy `(yard, factory, repair, mcv)` rebuild order.
pub const REBUILD_ROWS: &[(&str, &str, &str, &str)] = &[
    (
        YARD_LINKS[0].yard,
        YARD_LINKS[0].factory,
        YARD_LINKS[0].repair,
        YARD_LINKS[0].mcv,
    ),
    (
        YARD_LINKS[1].yard,
        YARD_LINKS[1].factory,
        YARD_LINKS[1].repair,
        YARD_LINKS[1].mcv,
    ),
    (
        YARD_LINKS[2].yard,
        YARD_LINKS[2].factory,
        YARD_LINKS[2].repair,
        YARD_LINKS[2].mcv,
    ),
];

pub fn yard_links(yard: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.yard == yard)
}

#[cfg(test)]
pub fn yard_links_at(index: usize) -> Option<&'static YardLinks> {
    YARD_LINKS.get(index)
}

pub fn yard_links_for(faction: Faction) -> &'static YardLinks {
    match faction {
        Faction::Alliance => &YARD_LINKS[0],
        Faction::Soviet => &YARD_LINKS[1],
        Faction::Yuri => &YARD_LINKS[2],
    }
}

#[cfg(test)]
pub fn yard_links_by_mcv(mcv: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.mcv == mcv)
}

pub fn yard_links_by_worker(worker: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.worker == worker)
}

pub fn yard_links_by_refinery(refinery: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.refinery == refinery)
}

pub fn yard_links_by_factory(factory: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.factory == factory)
}

#[cfg(test)]
pub fn mcv_tank(mcv: &str) -> Option<&'static str> {
    yard_links_by_mcv(mcv).map(|row| row.tank)
}

#[cfg(test)]
pub fn is_naval_yard(code: &str) -> bool {
    NAVAL_YARDS.contains(&code)
}

#[cfg(test)]
pub fn is_airfield(code: &str) -> bool {
    AIRFIELD_CODES.contains(&code)
}

pub fn is_repair_depot(code: &str) -> bool {
    REPAIR_CODES.contains(&code)
}

#[cfg(test)]
pub fn validates_links(book: &Book) -> bool {
    let field_ok = |code: &str, predicate: fn(&TypeFacts) -> bool| {
        !book.known(code) || predicate(book.facts(code))
    };
    YARD_LINKS.iter().all(|row| {
        field_ok(row.yard, |f| f.kind == Kind::ConYard)
            && field_ok(row.mcv, |f| f.role == Role::Mcv)
            && field_ok(row.worker, |f| f.role == Role::Miner)
            && field_ok(row.refinery, |f| f.kind == Kind::Refinery)
            && field_ok(row.factory, |f| f.kind == Kind::Factory)
            && field_ok(row.barracks, |f| f.kind == Kind::Barracks)
            && field_ok(row.radar, |f| f.kind == Kind::Radar)
            && field_ok(row.lab, |f| f.kind == Kind::Lab)
            && field_ok(row.repair, |f| f.kind == Kind::Repair)
            && field_ok(row.naval, |f| f.kind == Kind::Dock)
            && field_ok(row.power, |f| f.kind == Kind::Power)
            && field_ok(row.tank, |f| f.role == Role::Tank)
    })
}

#[allow(dead_code)]
pub struct FallbackProducerRow {
    pub code: &'static str,
    pub lane: Option<&'static str>,
    pub benefit: Option<i32>,
    pub source: &'static str,
}

/// No-rules production-lane priors formerly hard-coded in `production/clock.rs`.
/// A compiled book always uses its own `Stats.factory` and `units_cost`.
pub const FALLBACK_PRODUCERS: &[FallbackProducerRow] = &[
    FallbackProducerRow {
        code: "GAYARD",
        lane: Some("naval"),
        benefit: None,
        source: "production/clock.rs fallback producer prior; investment/coast.rs PORT",
    },
    FallbackProducerRow {
        code: "NAYARD",
        lane: Some("naval"),
        benefit: None,
        source: "production/clock.rs fallback producer prior; investment/coast.rs PORT",
    },
    FallbackProducerRow {
        code: "YAYARD",
        lane: Some("naval"),
        benefit: None,
        source: "production/clock.rs fallback producer prior; investment/coast.rs PORT",
    },
    FallbackProducerRow {
        code: "GAAIRC",
        lane: Some("aircraft"),
        benefit: None,
        source: "production/clock.rs fallback producer prior; research/human/OBJECTS.md ORCA Dock=GAAIRC,AMRADR",
    },
    FallbackProducerRow {
        code: "AMRADR",
        lane: Some("aircraft"),
        benefit: None,
        source: "production/clock.rs fallback producer prior; research/human/OPENINGS.md 美国空指为 AMRADR",
    },
    FallbackProducerRow {
        code: "NAINDP",
        lane: None,
        benefit: Some(750),
        source: "production/clock.rs no-rules benefit prior for NAINDP",
    },
];

pub fn fallback_producer(code: &str) -> Option<&'static FallbackProducerRow> {
    FALLBACK_PRODUCERS.iter().find(|row| row.code == code)
}

pub fn fallback_lane(code: &str) -> Option<&'static str> {
    fallback_producer(code).and_then(|row| row.lane)
}

pub fn fallback_benefit(code: &str) -> Option<i32> {
    fallback_producer(code).and_then(|row| row.benefit)
}

#[cfg(test)]
pub fn validates_producers(book: &Book) -> bool {
    FALLBACK_PRODUCERS.iter().all(|row| {
        row.lane.is_none_or(|lane| {
            !book.known(row.code) || book.get(row.code, "building", 0, None).factory == lane
        })
    })
}

/// Stock capturable oil derrick fallback code used when a book has no compiled
/// oil kind.
pub const OIL_DEFAULT: &str = "CAOILD";

/// Special hover/air/support unit code for the rocketeer drone.
pub const DRONE_CODE: &str = "DRON";

/// Yuri refinery is excluded from spy infiltration targets.
pub const SPY_EXCLUDED_CODE: &str = "YAREFN";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportanceRow {
    pub kinds: &'static [Kind],
    pub codes: &'static [&'static str],
    pub value: i64,
    pub source: &'static str,
}

/// Engineer rescue importance tiers from `emergency.rs`, checked in order.
/// Kind rows are rule-derived; code rows are explicit tactical overrides.
pub const IMPORTANCE: &[ImportanceRow] = &[
    ImportanceRow {
        kinds: &[Kind::ConYard],
        codes: &[],
        value: 5,
        source: "emergency.rs importance: construction yard 5",
    },
    ImportanceRow {
        kinds: &[Kind::Factory],
        codes: &["GTGCAN"],
        value: 4,
        source: "emergency.rs importance: factory 4; research/human/OBJECTS.md Grand Cannon GTGCAN 4",
    },
    ImportanceRow {
        kinds: &[Kind::Refinery, Kind::Lab],
        codes: &["NANRCT", "GAWEAT", "NAMISL", "YAPPET"],
        value: 3,
        source: "emergency.rs importance: refinery/lab 3; NANRCT/GAWEAT/NAMISL/YAPPET 3",
    },
    ImportanceRow {
        kinds: &[],
        codes: &["TESLA", "ATESLA", "YAPSYT", "GAAIRC", "AMRADR"],
        value: 2,
        source: "emergency.rs importance: Tesla defenses, psychic sensor and airfields 2",
    },
];

pub fn importance(book: &Book, code: &str) -> i64 {
    IMPORTANCE
        .iter()
        .find(|row| row.kinds.contains(&book.kind(code)) || row.codes.contains(&code))
        .map_or(0, |row| row.value)
}

#[cfg(test)]
fn kind_importance(kind: Kind) -> i64 {
    IMPORTANCE
        .iter()
        .find(|row| row.kinds.contains(&kind))
        .map_or(0, |row| row.value)
}

#[cfg(test)]
pub fn validates_importance(book: &Book) -> bool {
    IMPORTANCE.iter().all(|row| {
        row.codes.iter().all(|code| {
            let unique = IMPORTANCE
                .iter()
                .filter(|other| other.codes.contains(code))
                .count()
                == 1;
            !book.known(code)
                || unique
                    && book.facts(code).is_building
                    && kind_importance(book.kind(code)) <= row.value
        })
    })
}

#[allow(dead_code)]
pub struct RaidValueRow {
    pub kind: Kind,
    pub value: i32,
    pub source: &'static str,
}

pub const RAID_DEFAULT: i32 = 1;

/// Base target value used by `tactics.rs` before role-specific adjustments.
pub const RAID_VALUES: &[RaidValueRow] = &[
    RaidValueRow {
        kind: Kind::Refinery,
        value: 8,
        source: "tactics.rs raid_value: refinery 8",
    },
    RaidValueRow {
        kind: Kind::Factory,
        value: 7,
        source: "tactics.rs raid_value: factory 7",
    },
    RaidValueRow {
        kind: Kind::ConYard,
        value: 6,
        source: "tactics.rs raid_value: construction yard 6",
    },
    RaidValueRow {
        kind: Kind::Power,
        value: 5,
        source: "tactics.rs raid_value: power plant 5",
    },
    RaidValueRow {
        kind: Kind::Barracks,
        value: 4,
        source: "tactics.rs raid_value: barracks 4",
    },
    RaidValueRow {
        kind: Kind::Lab,
        value: 4,
        source: "tactics.rs raid_value: lab 4",
    },
    RaidValueRow {
        kind: Kind::Radar,
        value: 4,
        source: "tactics.rs raid_value: radar 4",
    },
];

pub fn raid_value(kind: Kind) -> i32 {
    RAID_VALUES
        .iter()
        .find(|row| row.kind == kind)
        .map_or(RAID_DEFAULT, |row| row.value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetValue {
    RaidScale,
    NeutralDefault,
    DroneMiner,
    DronePriceMin,
    DronePriceMax,
    SpyRefineryLowCash,
    SpyRefineryHighCash,
    SpyProducerBonus,
    SpyPowerAttackBonus,
}

#[allow(dead_code)]
pub struct TargetValueRow {
    pub key: TargetValue,
    pub value: i32,
    pub source: &'static str,
}

/// Scalar special-operation values from `tactics.rs`.
pub const TARGET_VALUE: &[TargetValueRow] = &[
    TargetValueRow {
        key: TargetValue::RaidScale,
        value: 330,
        source: "tactics.rs specialist base worth raid_value * 330",
    },
    TargetValueRow {
        key: TargetValue::NeutralDefault,
        value: 1650,
        source: "tactics.rs neutral site capture worth default 1650",
    },
    TargetValueRow {
        key: TargetValue::DroneMiner,
        value: 4100,
        source: "tactics.rs drone target miner worth 4100",
    },
    TargetValueRow {
        key: TargetValue::DronePriceMin,
        value: 350,
        source: "tactics.rs drone target price clamp lower bound 350",
    },
    TargetValueRow {
        key: TargetValue::DronePriceMax,
        value: 2300,
        source: "tactics.rs drone target price clamp upper bound 2300",
    },
    TargetValueRow {
        key: TargetValue::SpyRefineryLowCash,
        value: 2100,
        source: "tactics.rs spy refinery bonus when cash below threshold 2100",
    },
    TargetValueRow {
        key: TargetValue::SpyRefineryHighCash,
        value: 900,
        source: "tactics.rs spy refinery bonus at higher cash 900",
    },
    TargetValueRow {
        key: TargetValue::SpyProducerBonus,
        value: 1300,
        source: "tactics.rs spy factory/barracks bonus 1300",
    },
    TargetValueRow {
        key: TargetValue::SpyPowerAttackBonus,
        value: 2500,
        source: "tactics.rs spy power-plant attack directive bonus 2500",
    },
];

pub fn target_value(key: TargetValue) -> i32 {
    TARGET_VALUE
        .iter()
        .find(|row| row.key == key)
        .map_or(0, |row| row.value)
}

#[allow(dead_code)]
pub struct SiteCaptureRow {
    pub kind: Option<Kind>,
    pub codes: &'static [&'static str],
    pub worth: i32,
    pub source: &'static str,
}

/// Engineer capture worth for neutral sites in `tactics.rs`. Rows are checked
/// in order so the oil kind precedes code overrides.
pub const SITE_CAPTURE: &[SiteCaptureRow] = &[
    SiteCaptureRow {
        kind: Some(Kind::Oil),
        codes: &[],
        worth: 4900,
        source: "tactics.rs neutral oil derrick capture worth 4900",
    },
    SiteCaptureRow {
        kind: None,
        codes: &["CAAIRP"],
        worth: 3500,
        source: "tactics.rs neutral airport capture worth 3500",
    },
    SiteCaptureRow {
        kind: None,
        codes: &["CAMACH", "CAHOSP", "CATHOSP", "CAOUTP"],
        worth: 2400,
        source: "tactics.rs neutral tech buildings CAMACH/CAHOSP/CATHOSP/CAOUTP worth 2400",
    },
];

pub fn site_capture_worth(book: &Book, code: &str) -> i32 {
    let kind = book.kind(code);
    SITE_CAPTURE
        .iter()
        .find(|row| row.kind == Some(kind) || row.codes.contains(&code))
        .map_or(target_value(TargetValue::NeutralDefault), |row| row.worth)
}

#[allow(dead_code)]
pub struct EnemyCaptureRow {
    pub kind: Kind,
    pub normal: Option<i32>,
    pub assault: Option<i32>,
    pub source: &'static str,
}

/// Engineer capture worth for enemy structures in `tactics.rs`. A missing
/// branch keeps the base raid value instead (Barracks outside an assault).
pub const ENEMY_CAPTURE: &[EnemyCaptureRow] = &[
    EnemyCaptureRow {
        kind: Kind::ConYard,
        normal: Some(6600),
        assault: Some(14400),
        source: "tactics.rs enemy construction yard capture worth 6600/14400 under assault",
    },
    EnemyCaptureRow {
        kind: Kind::Factory,
        normal: Some(4900),
        assault: Some(9000),
        source: "tactics.rs enemy factory capture worth 4900/9000 under assault",
    },
    EnemyCaptureRow {
        kind: Kind::Refinery,
        normal: Some(4000),
        assault: Some(7800),
        source: "tactics.rs enemy refinery capture worth 4000/7800 under assault",
    },
    EnemyCaptureRow {
        kind: Kind::Oil,
        normal: Some(6500),
        assault: Some(6500),
        source: "tactics.rs enemy oil derrick capture worth 6500",
    },
    EnemyCaptureRow {
        kind: Kind::Barracks,
        normal: None,
        assault: Some(7400),
        source: "tactics.rs enemy barracks capture worth 7400 only under assault",
    },
];

pub fn enemy_capture_worth(kind: Kind, assault: bool) -> Option<i32> {
    let row = ENEMY_CAPTURE.iter().find(|row| row.kind == kind)?;
    if assault { row.assault } else { row.normal }
}

#[allow(dead_code)]
pub struct BridgeHutRow {
    pub code: &'static str,
    pub normal: i32,
    pub cut_off: i32,
    pub source: &'static str,
}

pub const BRIDGE_HUT: &[BridgeHutRow] = &[BridgeHutRow {
    code: "CABHUT",
    normal: 3400,
    cut_off: 8500,
    source: "tactics.rs bridge-repair CABHUT worth 3400/8500 when cutting off",
}];

pub fn bridge_hut(code: &str) -> Option<&'static BridgeHutRow> {
    BRIDGE_HUT.iter().find(|row| row.code == code)
}

#[allow(dead_code)]
pub struct SurveyBonusRow {
    pub kind: Option<Kind>,
    pub codes: &'static [&'static str],
    pub bonus: i32,
    pub requires_power: bool,
    pub source: &'static str,
}

/// Engineer landmark survey distance bonus from `tactics/survey.rs`.
pub const SURVEY_BONUS: &[SurveyBonusRow] = &[
    SurveyBonusRow {
        kind: Some(Kind::Oil),
        codes: &[],
        bonus: 12,
        requires_power: false,
        source: "tactics/survey.rs oil derrick landmark bonus 12",
    },
    SurveyBonusRow {
        kind: None,
        codes: &["CAAIRP"],
        bonus: 12,
        requires_power: false,
        source: "tactics/survey.rs airport landmark bonus 12",
    },
    SurveyBonusRow {
        kind: None,
        codes: &["CAPOWR"],
        bonus: 10,
        requires_power: true,
        source: "tactics/survey.rs power plant landmark bonus 10 when surplus below 40 and positive power",
    },
    SurveyBonusRow {
        kind: None,
        codes: &["CAMACH", "CAOUTP"],
        bonus: 6,
        requires_power: false,
        source: "tactics/survey.rs CAMACH/CAOUTP landmark bonus 6",
    },
];

pub fn survey_bonus(kind: Kind, code: &str) -> Option<&'static SurveyBonusRow> {
    SURVEY_BONUS
        .iter()
        .find(|row| row.kind == Some(kind) || row.codes.contains(&code))
}

#[allow(dead_code)]
pub struct SiteWorthRow {
    pub code: &'static str,
    pub worth: i32,
    pub source: &'static str,
}

/// Static territory site asset worth from `operations/targets.rs`.
pub const SITE_WORTH: &[SiteWorthRow] = &[
    SiteWorthRow {
        code: "CAOILD",
        worth: 2300,
        source: "operations/targets.rs site asset CAOILD 2300",
    },
    SiteWorthRow {
        code: "CAAIRP",
        worth: 1600,
        source: "operations/targets.rs site asset CAAIRP 1600",
    },
    SiteWorthRow {
        code: "CAHOSP",
        worth: 950,
        source: "operations/targets.rs site asset CAHOSP 950",
    },
    SiteWorthRow {
        code: "CAOUTP",
        worth: 950,
        source: "operations/targets.rs site asset CAOUTP 950",
    },
];

pub const SITE_WORTH_DEFAULT: i32 = 700;

pub fn site_worth(code: &str) -> i32 {
    SITE_WORTH
        .iter()
        .find(|row| row.code == code)
        .map_or(SITE_WORTH_DEFAULT, |row| row.worth)
}

#[allow(dead_code)]
pub struct ScoutSiteRow {
    pub code: &'static str,
    pub priority: i32,
    pub source: &'static str,
}

pub const SCOUT_SITE_DEFAULT: i32 = 1800;

/// Opening scouting-site priorities from `campaign.rs::choose_scout`.
pub const SCOUT_SITES: &[ScoutSiteRow] = &[
    ScoutSiteRow {
        code: "CAOILD",
        priority: 2800,
        source: "campaign.rs opening scout oil derrick priority 2800",
    },
    ScoutSiteRow {
        code: "CAAIRP",
        priority: 2200,
        source: "campaign.rs opening scout airport priority 2200",
    },
];

pub fn scout_site_priority(code: &str) -> i32 {
    SCOUT_SITES
        .iter()
        .find(|row| row.code == code)
        .map_or(SCOUT_SITE_DEFAULT, |row| row.priority)
}

#[cfg(test)]
pub fn validates_scout_sites(book: &Book) -> bool {
    SCOUT_SITES
        .iter()
        .all(|row| !book.known(row.code) || book.facts(row.code).is_building)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteAsset {
    Requested,
    ApproachGate,
    CrossingGate,
}

#[allow(dead_code)]
pub struct SiteAssetRow {
    pub asset: SiteAsset,
    pub value: i32,
    pub source: &'static str,
}

/// Synthetic asset floors assigned to generated districts and gates.
pub const SITE_ASSETS: &[SiteAssetRow] = &[
    SiteAssetRow {
        asset: SiteAsset::Requested,
        value: 900,
        source: "operations/targets.rs requested site asset 900",
    },
    SiteAssetRow {
        asset: SiteAsset::ApproachGate,
        value: 1800,
        source: "operations/targets.rs guarded approach gate asset 1800",
    },
    SiteAssetRow {
        asset: SiteAsset::CrossingGate,
        value: 1200,
        source: "operations/targets.rs survey crossing gate asset 1200",
    },
];

pub fn site_asset(asset: SiteAsset) -> i32 {
    SITE_ASSETS
        .iter()
        .find(|row| row.asset == asset)
        .map_or(0, |row| row.value)
}

#[allow(dead_code)]
pub struct ObjectiveValueRow {
    pub kind: Kind,
    pub normal: i32,
    pub technology: Option<i32>,
    pub source: &'static str,
}

/// Assault target priority by catalog kind. Fragility and defense coverage
/// are evaluated from live observations, not fixed code names.
#[allow(dead_code)]
pub struct AssaultValueRow {
    pub kind: Kind,
    pub value: i32,
    pub source: &'static str,
}

pub const ASSAULT_DEFAULT: i32 = 1000;
pub const ASSAULT_VALUES: &[AssaultValueRow] = &[
    AssaultValueRow {
        kind: Kind::ConYard,
        value: 6200,
        source: "fronts formation target priority: construction yard",
    },
    AssaultValueRow {
        kind: Kind::Superweapon,
        value: 5400,
        source: "fronts formation target priority: superweapon",
    },
    AssaultValueRow {
        kind: Kind::Factory,
        value: 4600,
        source: "fronts formation target priority: vehicle factory",
    },
    AssaultValueRow {
        kind: Kind::Barracks,
        value: 3400,
        source: "fronts formation target priority: barracks",
    },
    AssaultValueRow {
        kind: Kind::Lab,
        value: 3400,
        source: "fronts formation target priority: technology lab",
    },
    AssaultValueRow {
        kind: Kind::Refinery,
        value: 2600,
        source: "fronts formation target priority: refinery",
    },
    AssaultValueRow {
        kind: Kind::Dock,
        value: 2400,
        source: "fronts formation target priority: naval yard",
    },
    AssaultValueRow {
        kind: Kind::Radar,
        value: 2000,
        source: "fronts formation target priority: radar",
    },
    AssaultValueRow {
        kind: Kind::Power,
        value: 1900,
        source: "fronts formation target priority: power plant",
    },
    AssaultValueRow {
        kind: Kind::Repair,
        value: 1700,
        source: "fronts formation target priority: repair depot",
    },
    AssaultValueRow {
        kind: Kind::Economy,
        value: 1600,
        source: "fronts formation target priority: economy structure",
    },
    AssaultValueRow {
        kind: Kind::Oil,
        value: 1600,
        source: "fronts formation target priority: capturable oil structure",
    },
    AssaultValueRow {
        kind: Kind::Defense,
        value: 1500,
        source: "fronts formation target priority: defensive structure",
    },
    AssaultValueRow {
        kind: Kind::Other,
        value: 1000,
        source: "fronts formation target priority: unclassified building",
    },
];

pub fn assault_value(kind: Kind) -> i32 {
    ASSAULT_VALUES
        .iter()
        .find(|row| row.kind == kind)
        .map_or(ASSAULT_DEFAULT, |row| row.value)
}

pub const OBJECTIVE_DEFAULT: i32 = 900;
pub const OBJECTIVE_SUPER: i32 = 3500;

/// Enemy structure objective value by catalog kind in `operations/forces.rs`.
pub const OBJECTIVE_VALUES: &[ObjectiveValueRow] = &[
    ObjectiveValueRow {
        kind: Kind::ConYard,
        normal: 6000,
        technology: Some(3250),
        source: "operations/forces.rs objective: construction yard 6000, 3250 with technology knob",
    },
    ObjectiveValueRow {
        kind: Kind::Factory,
        normal: 4200,
        technology: None,
        source: "operations/forces.rs objective: factory 4200",
    },
    ObjectiveValueRow {
        kind: Kind::Barracks,
        normal: 3500,
        technology: None,
        source: "operations/forces.rs objective: barracks 3500",
    },
    ObjectiveValueRow {
        kind: Kind::Lab,
        normal: 3500,
        technology: None,
        source: "operations/forces.rs objective: lab 3500",
    },
    ObjectiveValueRow {
        kind: Kind::Refinery,
        normal: 2400,
        technology: None,
        source: "operations/forces.rs objective: refinery 2400",
    },
];

pub fn objective_value(kind: Kind, technology: bool) -> i32 {
    OBJECTIVE_VALUES
        .iter()
        .find(|row| row.kind == kind)
        .map_or(OBJECTIVE_DEFAULT, |row| {
            if technology {
                row.technology.unwrap_or(row.normal)
            } else {
                row.normal
            }
        })
}

#[allow(dead_code)]
pub struct EmplacementRow {
    pub code: &'static str,
    pub siege: bool,
    /// Selected for rear base defense in `watch/rear.rs` order.
    pub rear: bool,
    /// Barracks paired with this defense in `combat/siege.rs` reserve fire.
    pub barracks: Option<&'static str>,
    pub source: &'static str,
}

/// Forward base defense emplacements in `outpost/battery.rs` loop order.
pub const EMPLACEMENTS: &[EmplacementRow] = &[
    EmplacementRow {
        code: "GTGCAN",
        siege: true,
        rear: false,
        barracks: None,
        source: "outpost/battery.rs GTGCAN siege emplacement; research/human/OBJECTS.md Grand Cannon",
    },
    EmplacementRow {
        code: "GAPILL",
        siege: false,
        rear: true,
        barracks: Some("GAPILE"),
        source: "outpost/battery.rs GAPILL pillbox emplacement; combat/siege.rs GAPILE reserve",
    },
    EmplacementRow {
        code: "NALASR",
        siege: false,
        rear: true,
        barracks: Some("NAHAND"),
        source: "outpost/battery.rs NALASR sentry gun emplacement; combat/siege.rs NAHAND reserve",
    },
    EmplacementRow {
        code: "YAGGUN",
        siege: false,
        rear: false,
        barracks: Some("YABRCK"),
        source: "outpost/battery.rs YAGGUN gattling cannon emplacement; combat/siege.rs YABRCK reserve",
    },
    EmplacementRow {
        code: "TESLA",
        siege: false,
        rear: false,
        barracks: None,
        source: "outpost/battery.rs TESLA coil emplacement",
    },
];

#[allow(dead_code)]
pub struct ChargedDefenseRow {
    pub code: &'static str,
    pub source: &'static str,
}

/// Stock defenses that accept an electric-assault trooper recharge.
pub const CHARGED_DEFENSES: &[ChargedDefenseRow] = &[
    ChargedDefenseRow {
        code: "TESLA",
        source: "rulesmd [TESLA] powered coil; [SHK] AssaultBolt Report=TeslaTroopRechargeCoil",
    },
    ChargedDefenseRow {
        code: "ATESLA",
        source: "rulesmd [ATESLA] powered prism defense family",
    },
];

pub fn charged_defense(code: &str) -> bool {
    CHARGED_DEFENSES.iter().any(|row| row.code == code)
}

#[allow(dead_code)]
pub struct FortifyRow {
    pub code: &'static str,
    pub priority: i32,
    pub source: &'static str,
}

/// Home-facing ground-defense production priority. Stats and legality still
/// come from the current catalog and offers; this table only sequences kinds.
pub const FORTIFY: &[FortifyRow] = &[
    FortifyRow {
        code: "GAPILL",
        priority: 100,
        source: "fortify.rs cheap pillbox first line",
    },
    FortifyRow {
        code: "NALASR",
        priority: 100,
        source: "fortify.rs cheap sentry gun first line",
    },
    FortifyRow {
        code: "TESLA",
        priority: 96,
        source: "fortify.rs Tesla coil with electric-assault crew",
    },
    FortifyRow {
        code: "YAGGUN",
        priority: 82,
        source: "fortify.rs gattling cannon mixed line",
    },
    FortifyRow {
        code: "ATESLA",
        priority: 82,
        source: "fortify.rs prism tower mixed line",
    },
    FortifyRow {
        code: "GTGCAN",
        priority: 60,
        source: "fortify.rs long-range siege emplacement",
    },
];

pub const FORTIFY_DEFAULT: i32 = 55;

pub fn fortify_priority(code: &str) -> i32 {
    FORTIFY
        .iter()
        .find(|row| row.code == code)
        .map_or(FORTIFY_DEFAULT, |row| row.priority)
}

pub fn rear_emplacements() -> impl Iterator<Item = &'static str> {
    EMPLACEMENTS
        .iter()
        .filter(|row| row.rear)
        .map(|row| row.code)
}

pub fn barracks_emplacements() -> impl Iterator<Item = (&'static str, &'static str)> {
    EMPLACEMENTS
        .iter()
        .filter_map(|row| Some((row.barracks?, row.code)))
}

pub fn siege_emplacement() -> Option<&'static EmplacementRow> {
    EMPLACEMENTS.iter().find(|row| row.siege)
}

pub fn siege_code() -> &'static str {
    siege_emplacement().map_or("", |row| row.code)
}

#[cfg(test)]
pub fn validates_emplacements(book: &Book) -> bool {
    let barracks_ok = |code: &str| !book.known(code) || book.kind(code) == Kind::Barracks;
    EMPLACEMENTS.iter().all(|row| {
        let unique = EMPLACEMENTS
            .iter()
            .filter(|other| other.code == row.code)
            .count()
            == 1;
        let fits = !book.known(row.code) || {
            let gun = book.get(row.code, "building", 0, None).primary;
            let facts = book.facts(row.code);
            facts.is_building
                && facts.is_defense
                && gun.ground
                && gun.base > 0
                && gun.range > 0
                && gun.reload > 0
        };
        unique && fits && row.barracks.is_none_or(barracks_ok)
    })
}

#[cfg(test)]
pub fn validates_target_values(book: &Book) -> bool {
    let capturable = |code: &str| {
        !book.known(code) || book.facts(code).is_building && book.facts(code).is_capturable
    };
    let building = |code: &str| !book.known(code) || book.facts(code).is_building;
    SITE_CAPTURE
        .iter()
        .all(|row| row.codes.iter().all(|code| capturable(code)))
        && SURVEY_BONUS
            .iter()
            .all(|row| row.codes.iter().all(|code| capturable(code)))
        && SITE_WORTH.iter().all(|row| capturable(row.code))
        && BRIDGE_HUT.iter().all(|row| building(row.code))
}

pub const RADAR_SITE_CODES: &[&str] = &["GAAIRC", "AMRADR", "NARADR", "NAPSIS"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TechLadder {
    Radar,
    Lab,
}

#[allow(dead_code)]
pub struct TechLadderRow {
    pub stage: TechLadder,
    pub codes: &'static [&'static str],
    pub source: &'static str,
}

pub const TECH_LADDER: &[TechLadderRow] = &[
    TechLadderRow {
        stage: TechLadder::Radar,
        codes: RADAR_SITE_CODES,
        source: "grand/development radar choice; rulesmd GAAIRC/AMRADR/NARADR/NAPSIS Radar=yes",
    },
    TechLadderRow {
        stage: TechLadder::Lab,
        codes: LAB_CODES,
        source: "knowledge::LAB_CODES (YARD_LINKS lab column); grand/development lab choice",
    },
];

pub fn tech_ladder(stage: TechLadder) -> &'static [&'static str] {
    TECH_LADDER
        .iter()
        .find(|row| row.stage == stage)
        .map_or(&[], |row| row.codes)
}

#[cfg(test)]
pub fn validates_ladder(book: &Book) -> bool {
    TECH_LADDER.iter().all(|row| {
        row.codes.iter().all(|code| {
            !book.known(code)
                || match row.stage {
                    TechLadder::Radar => book.kind(code) == Kind::Radar,
                    TechLadder::Lab => book.kind(code) == Kind::Lab,
                }
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareStance {
    RushArmor,
    Air,
    Boom,
    Unknown,
}

#[allow(dead_code)]
pub struct ShareWeightsRow {
    pub stance: ShareStance,
    pub weights: [u8; 3],
    pub source: &'static str,
}

/// Static per-strategy economy/tech/army share priors from `grand/development`.
pub const SHARE_WEIGHTS: &[ShareWeightsRow] = &[
    ShareWeightsRow {
        stance: ShareStance::RushArmor,
        weights: [2, 7, 2],
        source: "grand/development.rs strategy shares: Rush/MassArmor 2/7/2",
    },
    ShareWeightsRow {
        stance: ShareStance::Air,
        weights: [3, 5, 2],
        source: "grand/development.rs strategy shares: Air 3/5/2",
    },
    ShareWeightsRow {
        stance: ShareStance::Boom,
        weights: [3, 2, 6],
        source: "grand/development.rs strategy shares: Expansion/Technology/Superweapon 3/2/6",
    },
    ShareWeightsRow {
        stance: ShareStance::Unknown,
        weights: [4, 3, 3],
        source: "grand/development.rs strategy shares: Unknown 4/3/3",
    },
];

pub fn share_weights(stance: ShareStance) -> [u8; 3] {
    SHARE_WEIGHTS
        .iter()
        .find(|row| row.stance == stance)
        .map_or([0; 3], |row| row.weights)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TechCondition {
    Lab,
    LabExposed,
    LabGround,
    LabOwned,
    NavalPresence,
    Always,
    NoEnemyYard,
    OwnAir,
    OwnAirRadar,
    EnemyBombers,
    Owned,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TechContext {
    pub lab: bool,
    pub radar: bool,
    pub air: usize,
    pub aa: usize,
    pub ground: usize,
    pub naval: usize,
    pub enemy_ships: usize,
    pub enemy_aircraft: usize,
    pub enemy_bombers: usize,
    pub enemy_yard: bool,
    pub owned: bool,
}

#[allow(dead_code)]
pub struct TechWeightRow {
    pub codes: &'static [&'static str],
    pub condition: TechCondition,
    pub weight: i32,
    pub source: &'static str,
}

/// Capability-loss weight overrides from `strategic/technology.rs`, in the
/// original match-arm order. Flat values keep every condition explicit.
pub const TECH_WEIGHTS: &[TechWeightRow] = &[
    TechWeightRow {
        codes: &["ZEP"],
        condition: TechCondition::LabExposed,
        weight: 5600,
        source: "strategic/technology.rs ZEP lab damage 4900 + 700 when exposed",
    },
    TechWeightRow {
        codes: &["ZEP"],
        condition: TechCondition::Lab,
        weight: 4900,
        source: "strategic/technology.rs ZEP lab damage 4900",
    },
    TechWeightRow {
        codes: &["SREF"],
        condition: TechCondition::LabGround,
        weight: 5500,
        source: "strategic/technology.rs SREF lab damage 4900 + 600 when ground >= 3",
    },
    TechWeightRow {
        codes: &["SREF"],
        condition: TechCondition::Lab,
        weight: 4900,
        source: "strategic/technology.rs SREF lab damage 4900",
    },
    TechWeightRow {
        codes: &["MIND", "DISK"],
        condition: TechCondition::LabExposed,
        weight: 4800,
        source: "strategic/technology.rs MIND/DISK lab damage 4400 + 400 when exposed",
    },
    TechWeightRow {
        codes: &["MIND", "DISK"],
        condition: TechCondition::Lab,
        weight: 4400,
        source: "strategic/technology.rs MIND/DISK lab damage 4400",
    },
    TechWeightRow {
        codes: &["MGTK", "BFRT", "APOC", "SCHP"],
        condition: TechCondition::LabOwned,
        weight: 2350,
        source: "strategic/technology.rs owned lab-gated unit 2350",
    },
    TechWeightRow {
        codes: &["CARRIER", "DRED", "BSUB"],
        condition: TechCondition::NavalPresence,
        weight: 3200,
        source: "strategic/technology.rs capital ship 3200 when naval presence",
    },
    TechWeightRow {
        codes: &["ZEP", "SREF", "MIND", "DISK"],
        condition: TechCondition::Always,
        weight: 1850,
        source: "strategic/technology.rs special unit base weight 1850",
    },
    TechWeightRow {
        codes: &["AMCV", "SMCV", "PCV"],
        condition: TechCondition::NoEnemyYard,
        weight: 2550,
        source: "strategic/technology.rs MCV 2550 when no enemy yard is known",
    },
    TechWeightRow {
        codes: &["FLAKT"],
        condition: TechCondition::OwnAirRadar,
        weight: 4150,
        source: "strategic/technology.rs FLAKT 4150 with own air and radar",
    },
    TechWeightRow {
        codes: &["FLAKT"],
        condition: TechCondition::OwnAir,
        weight: 3250,
        source: "strategic/technology.rs FLAKT 3250 with own air",
    },
    TechWeightRow {
        codes: &["ORCA", "BEAG"],
        condition: TechCondition::EnemyBombers,
        weight: 4700,
        source: "strategic/technology.rs ORCA/BEAG 4700 when enemy bombers exist",
    },
    TechWeightRow {
        codes: &["JUMPJET"],
        condition: TechCondition::Owned,
        weight: 3050,
        source: "strategic/technology.rs JUMPJET 3050 when enemy owns one",
    },
];

fn tech_condition_holds(condition: TechCondition, ctx: &TechContext) -> bool {
    match condition {
        TechCondition::Lab => ctx.lab,
        TechCondition::LabExposed => ctx.lab && ctx.aa <= ctx.enemy_aircraft,
        TechCondition::LabGround => ctx.lab && ctx.ground >= 3,
        TechCondition::LabOwned => ctx.lab && ctx.owned,
        TechCondition::NavalPresence => ctx.naval + ctx.enemy_ships > 0,
        TechCondition::Always => true,
        TechCondition::NoEnemyYard => !ctx.enemy_yard,
        TechCondition::OwnAir => ctx.air > 0,
        TechCondition::OwnAirRadar => ctx.air > 0 && ctx.radar,
        TechCondition::EnemyBombers => ctx.enemy_bombers > 0,
        TechCondition::Owned => ctx.owned,
    }
}

pub fn tech_weight(product: &str, ctx: &TechContext) -> Option<i32> {
    TECH_WEIGHTS
        .iter()
        .find(|row| row.codes.contains(&product) && tech_condition_holds(row.condition, ctx))
        .map(|row| row.weight)
}

#[allow(dead_code)]
pub struct LabProductRow {
    pub lab: &'static str,
    pub product: &'static str,
    pub source: &'static str,
}

/// Lab-gated premium product denied by destroying the unique opponent lab in
/// `disruption/siege.rs`. Producer and base are `YARD_LINKS` fields.
pub const LAB_DENIAL: &[LabProductRow] = &[
    LabProductRow {
        lab: "GATECH",
        product: "SREF",
        source: "disruption/siege.rs GATECH denial SREF; research/human/OBJECTS.md Chrono Legionnaire",
    },
    LabProductRow {
        lab: "NATECH",
        product: "APOC",
        source: "disruption/siege.rs NATECH denial APOC; research/human/OBJECTS.md Apocalypse Tank",
    },
    LabProductRow {
        lab: "YATECH",
        product: "MIND",
        source: "disruption/siege.rs YATECH denial MIND; research/human/OBJECTS.md Master Mind",
    },
];

pub fn lab_product(lab: &str) -> Option<&'static str> {
    LAB_DENIAL
        .iter()
        .find(|row| row.lab == lab)
        .map(|row| row.product)
}

pub fn yard_links_by_lab(lab: &str) -> Option<&'static YardLinks> {
    YARD_LINKS.iter().find(|row| row.lab == lab)
}

#[cfg(test)]
pub fn validates_lab_products(book: &Book) -> bool {
    LAB_DENIAL.iter().all(|row| {
        let unique = LAB_DENIAL
            .iter()
            .filter(|other| other.product == row.product)
            .count()
            == 1;
        let lab_ok = !book.known(row.lab) || book.kind(row.lab) == Kind::Lab;
        let product_ok = !book.known(row.product) || !book.facts(row.product).is_building;
        let link_ok = yard_links_by_lab(row.lab).is_some();
        unique && lab_ok && product_ok && link_ok
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TechPremium {
    SingleFactory,
    SinglePad,
    ExtraPad,
    AirBlockerOutage,
    AirBlocker,
    RoboControl,
}

#[allow(dead_code)]
pub struct TechPremiumRow {
    pub premium: TechPremium,
    pub value: i32,
    pub source: &'static str,
}

/// Flat target premiums added by `strategic/technology.rs`.
pub const TECH_PREMIUMS: &[TechPremiumRow] = &[
    TechPremiumRow {
        premium: TechPremium::SingleFactory,
        value: 1750,
        source: "strategic/technology.rs single enemy factory premium 1750",
    },
    TechPremiumRow {
        premium: TechPremium::SinglePad,
        value: 4900,
        source: "strategic/technology.rs last enemy airfield pad premium 4900",
    },
    TechPremiumRow {
        premium: TechPremium::ExtraPad,
        value: 2300,
        source: "strategic/technology.rs redundant enemy airfield pad premium 2300",
    },
    TechPremiumRow {
        premium: TechPremium::AirBlockerOutage,
        value: 4200,
        source: "strategic/technology.rs air blocker outage premium 4200",
    },
    TechPremiumRow {
        premium: TechPremium::AirBlocker,
        value: 3200,
        source: "strategic/technology.rs air blocker premium 3200",
    },
    TechPremiumRow {
        premium: TechPremium::RoboControl,
        value: 3000,
        source: "strategic/technology.rs GAROBO with ROBO premium 3000",
    },
];

pub fn tech_premium(premium: TechPremium) -> i32 {
    TECH_PREMIUMS
        .iter()
        .find(|row| row.premium == premium)
        .map_or(0, |row| row.value)
}

/// Robot Control Center building and its robot unit.
pub const ROBO_CONTROL: (&str, &str) = ("GAROBO", "ROBO");

#[cfg(test)]
pub fn validates_technology(book: &Book) -> bool {
    let unit = |code: &str| !book.known(code) || !book.facts(code).is_building;
    let aircraft = |code: &str| {
        !book.known(code)
            || book.facts(code).lane == Lane::Aircraft
            || book.facts(code).role == Role::Aircraft
    };
    TECH_WEIGHTS
        .iter()
        .all(|row| row.codes.iter().all(|code| unit(code)))
        && BOMBER_CODES.iter().all(|code| aircraft(code))
        && TECH_AIR_CODES.iter().all(|code| unit(code))
        && (!book.known(ROBO_CONTROL.0) || book.facts(ROBO_CONTROL.0).is_building)
        && unit(ROBO_CONTROL.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests::compile;

    #[test]
    fn knowledge_rows_agree_with_rule_facts() {
        let b = compile(
            "[VehicleTypes]\n10=BFRT\n11=FV\n12=HTK\n[InfantryTypes]\n10=BORIS\n11=ENGINEER\n12=SHK\n[SHK]\nSecondary=AssaultBolt\n[AssaultBolt]\nDamage=10\nROF=25\nRange=1.83\nWarhead=ElectricAssault\n[ElectricAssault]\nElectricAssault=yes\n[FV]\nPassengers=1\nGunner=yes\n[HTK]\nPassengers=5\n[BFRT]\nPassengers=5\nOpenTopped=yes\n[BORIS]\nPrimary=AKM\nSecondary=Flare\nAirstrikeTeam=2\n[AKM]\nDamage=65\nROF=20\nRange=7\nWarhead=BORISWH\n[BORISWH]\nVerses=100%,100%,100%\n[Flare]\nDamage=1\nROF=60\nRange=12\nWarhead=AirstrikeFlare\n[AirstrikeFlare]\nAirstrike=yes\n[ENGINEER]\nPrimary=DefuseKit\n[DefuseKit]\nDamage=1\nROF=20\nRange=1.5\nWarhead=BombDisarm\n[BombDisarm]\nBombDisarm=yes
[DRON]
Primary=Jump
[Jump]
LimboLaunch=yes",
        );
        assert!(validates(&b));
        assert!(validates_groups(&b));
        assert!(supports(b.facts("BORIS"), Mechanic::Airstrike));
        assert!(supports(b.facts("SHK"), Mechanic::ElectricAssault));
        assert!(supports(b.facts("ENGINEER"), Mechanic::BombDisarm));
        assert!(group(b.facts("BFRT"), Group::CrewCarrier));
    }

    const LINKS_FIXTURE: &str = "\
[General]
BaseUnit=AMCV
PrerequisiteTech=GATECH,NATECH,YATECH
[VehicleTypes]
40=AMCV
41=CMIN
42=MTNK
[HARV]
Harvester=yes
[AMCV]
Speed=4
[CMIN]
Harvester=yes
[MTNK]
Primary=Gun
[BuildingTypes]
40=GACNST
41=GAREFN
42=GAWEAP
43=GAPILE
44=GAAIRC
45=GATECH
46=GADEPT
47=GAYARD
48=GAPOWR
[GACNST]
ConstructionYard=yes
[GAREFN]
DockUnload=yes
NumberOfDocks=1
[GAWEAP]
Factory=UnitType
[GAPILE]
Factory=InfantryType
[GAAIRC]
Radar=yes
Factory=AircraftType
[GATECH]
Power=-100
[GADEPT]
UnitRepair=yes
[GAYARD]
Factory=UnitType
Naval=yes
[GAPOWR]
Power=150
";

    #[test]
    fn curated_code_sets_match_legacy_lists_and_validate() {
        assert_eq!(
            code_set(CodeSet::Tanks),
            &["HTNK", "MTNK", "LTNK", "TTNK", "TNKD", "MGTK", "APOC"][..]
        );
        assert_eq!(code_set(CodeSet::Scouts), &["ADOG", "DOG"][..]);
        assert_eq!(
            code_set(CodeSet::Tech),
            &[
                "CAOILD", "CAAIRP", "CAPOWR", "CAMACH", "CATHOSP", "CAHOSP", "CAOUTP", "CASLAB"
            ][..]
        );
        assert!(contains_code(CodeSet::Tanks, "APOC"));
        assert!(!contains_code(CodeSet::Tanks, "CUSTOM"));

        let stock = compile(
            "[VehicleTypes]\n50=HTNK\n[InfantryTypes]\n50=DOG\n51=ADOG\n[BuildingTypes]\n50=CAOILD\n51=CASLAB\n[DOG]\nSpeed=8\n[ADOG]\nSpeed=8\n[CAOILD]\nCapturable=yes\n[CASLAB]\nCapturable=yes\n",
        );
        assert!(validates_sets(&stock));
        let conflicts = [
            (
                "tank_as_building",
                "[BuildingTypes]\n60=HTNK\n[HTNK]\nPower=10",
            ),
            (
                "tank_as_infantry",
                "[InfantryTypes]\n60=HTNK\n[HTNK]\nSpeed=6",
            ),
            ("scout_as_vehicle", "[VehicleTypes]\n60=DOG\n[DOG]\nSpeed=8"),
            (
                "tech_not_capturable",
                "[BuildingTypes]\n60=CAOILD\n[CAOILD]\nPower=10",
            ),
            (
                "tech_as_unit",
                "[VehicleTypes]\n60=CASLAB\n[CASLAB]\nSpeed=4",
            ),
        ];
        for (id, ini) in conflicts {
            assert!(!validates_sets(&compile(ini)), "{id}");
        }
    }

    #[test]
    fn dock_rows_preserve_geometry_and_fall_back_safely() {
        let at = Cell(10, 20);
        let stock = compile(
            "[BuildingTypes]\n50=GAREFN\n51=YAREFN\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[YAREFN]\nDockUnload=yes\nNumberOfDocks=1\n",
        );
        assert!(validates_docks(&stock));
        assert_eq!(unloading_pad(&stock, "GAREFN", at), Cell(13, 21));
        assert_eq!(unloading_pad(&stock, "YAREFN", at), at);
        assert_eq!(unloading_pad(&stock, "XREFN", at), Cell(13, 21));
        assert_eq!(unloading_pad_stock("UNKNOWN", at), Cell(13, 21));

        let renamed =
            compile("[BuildingTypes]\n50=XREFN\n[XREFN]\nDockUnload=yes\nNumberOfDocks=1\n");
        assert!(validates_docks(&renamed));
        assert_eq!(unloading_pad(&renamed, "XREFN", at), Cell(13, 21));

        let fallback = Book::default();
        assert_eq!(unloading_pad(&fallback, "YAREFN", at), at);
        let conflict = compile("[BuildingTypes]\n50=YAREFN\n[YAREFN]\nPower=100\n");
        assert!(!validates_docks(&conflict));
        assert_eq!(unloading_pad(&conflict, "YAREFN", at), Cell(13, 21));
    }

    #[test]
    fn country_signatures_preserve_mapping_and_validate_classes() {
        let cases: &[(&str, Option<&str>)] = &[
            ("America", Some("AMRADR")),
            ("Korea", Some("BEAG")),
            ("France", Some("GTGCAN")),
            ("Germany", Some("TNKD")),
            ("Britain", Some("SNIPE")),
            ("Libya", Some("DTRUCK")),
            ("Iraq", Some("DESO")),
            ("Cuba", Some("TERROR")),
            ("Russia", Some("TTNK")),
            ("Yuri", Some("YURI")),
            ("Unknown", None),
            ("Mars", None),
        ];
        for (country, expected) in cases {
            assert_eq!(country_signature(country), *expected, "{country}");
        }
        assert_eq!(
            crate::campaign::Country::America.signature(),
            Some("AMRADR")
        );
        assert_eq!(crate::campaign::Country::Unknown.signature(), None);

        let stock = compile(
            "[BuildingTypes]\n50=AMRADR\n51=GTGCAN\n[AMRADR]\nRadar=yes\n[GTGCAN]\nPower=-20\nPrimary=Gun\n",
        );
        assert!(validates_countries(&stock));
        let bad_building = compile("[BuildingTypes]\n52=SNIPE\n[SNIPE]\nPower=-10\n");
        assert!(!validates_countries(&bad_building));
        let bad_unit = compile("[VehicleTypes]\n52=AMRADR\n[AMRADR]\nSpeed=4\n");
        assert!(!validates_countries(&bad_unit));
    }

    #[test]
    fn factory_products_preserve_legacy_archetypes() {
        let cases: &[(&str, &str, Option<&str>)] = &[
            ("vehicle", "NAWEAP", Some("HTNK")),
            ("vehicle", "YAWEAP", Some("LTNK")),
            ("vehicle", "GAWEAP", Some("MTNK")),
            ("vehicle", "CUSTOM", Some("MTNK")),
            ("infantry", "NAHAND", Some("E2")),
            ("infantry", "YABRCK", Some("INIT")),
            ("infantry", "GAPILE", Some("E1")),
            ("infantry", "CUSTOM", Some("E1")),
            ("aircraft", "GAAIRC", Some("ORCA")),
            ("aircraft", "ANY", Some("ORCA")),
            ("naval", "NAYARD", None),
            ("building", "GACNST", None),
        ];
        for (lane, factory, expected) in cases {
            assert_eq!(
                factory_product(lane, factory),
                *expected,
                "{lane}/{factory}"
            );
        }

        let stock = compile(
            "[BuildingTypes]\n50=NAWEAP\n51=NAHAND\n[NAWEAP]\nFactory=UnitType\n[NAHAND]\nFactory=InfantryType\n[VehicleTypes]\n50=HTNK\n[HTNK]\nSpeed=6\n[InfantryTypes]\n50=E2\n[E2]\nSpeed=4\n[AircraftTypes]\n50=ORCA\n[ORCA]\nStrength=50\n",
        );
        assert!(validates_factory_products(&stock));
        let bad_factory = compile("[BuildingTypes]\n50=NAWEAP\n[NAWEAP]\nFactory=BuildingType\n");
        assert!(!validates_factory_products(&bad_factory));
        let bad_product = compile("[BuildingTypes]\n50=HTNK\n[HTNK]\nPower=10\n");
        assert!(!validates_factory_products(&bad_product));
    }

    #[test]
    fn yard_links_match_legacy_faction_and_rebuild_rows() {
        assert_eq!(YARD_CODES, ["GACNST", "NACNST", "YACNST"]);
        assert_eq!(MCV_CODES, ["AMCV", "SMCV", "PCV"]);
        assert_eq!(WORKER_CODES, ["CMIN", "HARV", "SMIN"]);
        assert_eq!(REFINERY_CODES, ["GAREFN", "NAREFN", "YAREFN"]);
        assert_eq!(FACTORY_CODES, ["GAWEAP", "NAWEAP", "YAWEAP"]);
        assert_eq!(BARRACKS_CODES, ["GAPILE", "NAHAND", "YABRCK"]);
        assert_eq!(LAB_CODES, ["GATECH", "NATECH", "YATECH"]);
        assert_eq!(REPAIR_CODES, ["GADEPT", "NADEPT", "YAGRND"]);
        assert_eq!(NAVAL_YARDS, ["GAYARD", "NAYARD", "YAYARD"]);
        assert_eq!(AIRFIELD_CODES, ["GAAIRC", "AMRADR"]);
        assert_eq!(
            REBUILD_ROWS,
            &[
                ("GACNST", "GAWEAP", "GADEPT", "AMCV"),
                ("NACNST", "NAWEAP", "NADEPT", "SMCV"),
                ("YACNST", "YAWEAP", "YAGRND", "PCV"),
            ][..]
        );
        assert_eq!(crate::strategic::REBUILD, REBUILD_ROWS);

        assert_eq!(yard_links("NACNST").unwrap().factory, "NAWEAP");
        assert_eq!(yard_links("YACNST").unwrap().repair, "YAGRND");
        assert_eq!(yard_links_at(2).unwrap().yard, "YACNST");
        assert!(yard_links_at(3).is_none());
        assert_eq!(yard_links("CUSTOM"), None);
        assert_eq!(yard_links_by_mcv("SMCV").unwrap().tank, "HTNK");
        assert_eq!(yard_links_by_factory("YAWEAP").unwrap().tank, "LTNK");
        assert_eq!(yard_links_by_refinery("GAREFN").unwrap().yard, "GACNST");
        assert_eq!(yard_links_by_worker("SMIN").unwrap().refinery, "YAREFN");
        assert_eq!(mcv_tank("PCV"), Some("LTNK"));
        assert_eq!(mcv_tank("CUSTOM"), None);
        assert!(is_naval_yard("NAYARD"));
        assert!(is_airfield("AMRADR"));
        assert!(is_repair_depot("YAGRND"));
        assert!(!is_naval_yard("GAWEAP"));
        assert!(!is_airfield("NALASR"));
        assert!(!is_repair_depot("GACNST"));
        assert_eq!(fallback_lane("YAYARD"), Some("naval"));
        assert_eq!(fallback_lane("AMRADR"), Some("aircraft"));
        assert_eq!(fallback_lane("CUSTOM"), None);
        assert_eq!(fallback_benefit("NAINDP"), Some(750));
        assert_eq!(fallback_benefit("CUSTOM"), None);

        let stock = compile(LINKS_FIXTURE);
        assert!(validates_links(&stock));
        assert!(validates_producers(&stock));

        let conflicts = [
            (
                "yard_not_conyard",
                "[BuildingTypes]\n60=GACNST\n[GACNST]\nPower=10",
            ),
            (
                "refinery_not_refinery",
                "[BuildingTypes]\n60=GAREFN\n[GAREFN]\nPower=10",
            ),
            (
                "factory_not_factory",
                "[BuildingTypes]\n60=GAWEAP\n[GAWEAP]\nPower=10",
            ),
            (
                "barracks_not_barracks",
                "[BuildingTypes]\n60=GAPILE\n[GAPILE]\nPower=10",
            ),
            (
                "radar_not_radar",
                "[BuildingTypes]\n60=GAAIRC\n[GAAIRC]\nPower=-10",
            ),
            (
                "lab_not_lab",
                "[BuildingTypes]\n60=GATECH\n[GATECH]\nPower=10",
            ),
            (
                "repair_not_repair",
                "[BuildingTypes]\n60=GADEPT\n[GADEPT]\nPower=10",
            ),
            (
                "naval_not_dock",
                "[BuildingTypes]\n60=GAYARD\n[GAYARD]\nPower=10",
            ),
            (
                "power_not_power",
                "[BuildingTypes]\n60=GAPOWR\n[GAPOWR]\nPower=-10",
            ),
            ("mcv_not_mcv", "[VehicleTypes]\n60=AMCV\n[AMCV]\nSpeed=4"),
            (
                "worker_not_miner",
                "[VehicleTypes]\n60=CMIN\n[CMIN]\nSpeed=4",
            ),
            ("tank_not_tank", "[VehicleTypes]\n60=MTNK\n[MTNK]\nSpeed=4"),
        ];
        for (id, ini) in conflicts {
            assert!(!validates_links(&compile(ini)), "{id}");
        }
        let bad_producer =
            compile("[BuildingTypes]\n60=GAAIRC\n[GAAIRC]\nRadar=yes\nFactory=BuildingType\n");
        assert!(!validates_producers(&bad_producer));
    }

    #[test]
    fn importance_rows_preserve_tiers_and_validate() {
        let book = compile(
            "[General]\nPrerequisiteTech=GATECH\n[BuildingTypes]\n60=GACNST\n61=GAWEAP\n62=GAREFN\n63=GATECH\n64=GTGCAN\n65=NANRCT\n66=GAAIRC\n[GACNST]\nConstructionYard=yes\n[GAWEAP]\nFactory=UnitType\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[GATECH]\nPower=-100\n[GTGCAN]\nPower=-20\n[NANRCT]\nPower=200\n[GAAIRC]\nRadar=yes\nFactory=AircraftType\n",
        );
        assert!(validates_importance(&book));
        let cases: &[(&str, i64)] = &[
            ("GACNST", 5),
            ("GAWEAP", 4),
            ("GTGCAN", 4),
            ("GAREFN", 3),
            ("GATECH", 3),
            ("NANRCT", 3),
            ("GAAIRC", 2),
            ("AMRADR", 2),
            ("TESLA", 2),
            ("GAPILE", 0),
            ("CUSTOM", 0),
        ];
        for (code, expected) in cases {
            assert_eq!(importance(&book, code), *expected, "{code}");
        }
        let vehicle_cannon = compile("[VehicleTypes]\n60=GTGCAN\n[GTGCAN]\nSpeed=4\n");
        assert!(!validates_importance(&vehicle_cannon));
        assert_eq!(importance(&vehicle_cannon, "GTGCAN"), 4);
        let yard_cannon = compile("[BuildingTypes]\n60=GTGCAN\n[GTGCAN]\nConstructionYard=yes\n");
        assert!(!validates_importance(&yard_cannon));
        assert_eq!(importance(&yard_cannon, "GTGCAN"), 5);
        let bad_airfield = compile("[VehicleTypes]\n60=GAAIRC\n[GAAIRC]\nSpeed=4\n");
        assert!(!validates_importance(&bad_airfield));
    }

    #[test]
    fn target_value_tables_preserve_legacy_values() {
        let book = compile(
            "[BuildingTypes]\n60=CAOILD\n61=CAAIRP\n62=CAMACH\n63=CAHOSP\n64=CATHOSP\n65=CAOUTP\n66=CAPOWR\n67=CABHUT\n[CAOILD]\nCapturable=yes\nProduceCashAmount=20\nProduceCashDelay=100\nProduceCashStartup=1000\n[CAAIRP]\nCapturable=yes\n[CAMACH]\nCapturable=yes\n[CAHOSP]\nCapturable=yes\n[CATHOSP]\nCapturable=yes\n[CAOUTP]\nCapturable=yes\n[CAPOWR]\nCapturable=yes\n[CABHUT]\nCapturable=yes\n",
        );
        assert!(validates_target_values(&book));
        assert_eq!(raid_value(Kind::Refinery), 8);
        assert_eq!(raid_value(Kind::Factory), 7);
        assert_eq!(raid_value(Kind::ConYard), 6);
        assert_eq!(raid_value(Kind::Power), 5);
        assert_eq!(raid_value(Kind::Barracks), 4);
        assert_eq!(raid_value(Kind::Lab), 4);
        assert_eq!(raid_value(Kind::Radar), 4);
        assert_eq!(raid_value(Kind::Defense), RAID_DEFAULT);

        let values: &[(TargetValue, i32)] = &[
            (TargetValue::RaidScale, 330),
            (TargetValue::NeutralDefault, 1650),
            (TargetValue::DroneMiner, 4100),
            (TargetValue::DronePriceMin, 350),
            (TargetValue::DronePriceMax, 2300),
            (TargetValue::SpyRefineryLowCash, 2100),
            (TargetValue::SpyRefineryHighCash, 900),
            (TargetValue::SpyProducerBonus, 1300),
            (TargetValue::SpyPowerAttackBonus, 2500),
        ];
        for (key, expected) in values {
            assert_eq!(target_value(*key), *expected, "{key:?}");
        }

        let captures: &[(&str, i32)] = &[
            ("CAOILD", 4900),
            ("CAAIRP", 3500),
            ("CAMACH", 2400),
            ("CAHOSP", 2400),
            ("CATHOSP", 2400),
            ("CAOUTP", 2400),
            ("CUSTOM", 1650),
        ];
        for (code, expected) in captures {
            assert_eq!(site_capture_worth(&book, code), *expected, "{code}");
        }
        let enemy: &[(Kind, bool, Option<i32>)] = &[
            (Kind::ConYard, false, Some(6600)),
            (Kind::ConYard, true, Some(14400)),
            (Kind::Factory, false, Some(4900)),
            (Kind::Factory, true, Some(9000)),
            (Kind::Refinery, false, Some(4000)),
            (Kind::Refinery, true, Some(7800)),
            (Kind::Oil, false, Some(6500)),
            (Kind::Oil, true, Some(6500)),
            (Kind::Barracks, false, None),
            (Kind::Barracks, true, Some(7400)),
            (Kind::Power, true, None),
        ];
        for (kind, assault, expected) in enemy {
            assert_eq!(
                enemy_capture_worth(*kind, *assault),
                *expected,
                "{kind:?}/{assault}"
            );
        }
        let hut = bridge_hut("CABHUT").unwrap();
        assert_eq!((hut.normal, hut.cut_off), (3400, 8500));
        assert!(bridge_hut("CUSTOM").is_none());
        assert_eq!(survey_bonus(Kind::Oil, "CAOILD").unwrap().bonus, 12);
        let airport = survey_bonus(Kind::Other, "CAAIRP").unwrap();
        assert_eq!((airport.bonus, airport.requires_power), (12, false));
        let power = survey_bonus(Kind::Other, "CAPOWR").unwrap();
        assert_eq!((power.bonus, power.requires_power), (10, true));
        assert_eq!(survey_bonus(Kind::Other, "CAMACH").unwrap().bonus, 6);
        assert_eq!(survey_bonus(Kind::Other, "CAOUTP").unwrap().bonus, 6);
        assert!(survey_bonus(Kind::Other, "CAHOSP").is_none());
        assert!(survey_bonus(Kind::Other, "CUSTOM").is_none());

        let worths: &[(&str, i32)] = &[
            ("CAOILD", 2300),
            ("CAAIRP", 1600),
            ("CAHOSP", 950),
            ("CAOUTP", 950),
            ("CAMACH", 700),
        ];
        for (code, expected) in worths {
            assert_eq!(site_worth(code), *expected, "{code}");
        }
        assert_eq!(site_worth("CUSTOM"), SITE_WORTH_DEFAULT);
        assert_eq!(site_asset(SiteAsset::Requested), 900);
        assert_eq!(site_asset(SiteAsset::ApproachGate), 1800);
        assert_eq!(site_asset(SiteAsset::CrossingGate), 1200);
        assert_eq!(objective_value(Kind::ConYard, false), 6000);
        assert_eq!(objective_value(Kind::ConYard, true), 3250);
        assert_eq!(objective_value(Kind::Factory, true), 4200);
        assert_eq!(objective_value(Kind::Barracks, false), 3500);
        assert_eq!(objective_value(Kind::Lab, false), 3500);
        assert_eq!(objective_value(Kind::Refinery, false), 2400);
        assert_eq!(objective_value(Kind::Power, false), OBJECTIVE_DEFAULT);
        assert_eq!(OBJECTIVE_SUPER, 3500);

        let uncapturable = compile("[BuildingTypes]\n60=CAAIRP\n[CAAIRP]\nPower=-10\n");
        assert!(!validates_target_values(&uncapturable));
        let unit_hut = compile("[VehicleTypes]\n60=CABHUT\n[CABHUT]\nSpeed=4\n");
        assert!(!validates_target_values(&unit_hut));
    }

    #[test]
    fn emplacement_rows_preserve_order_and_validate_defenses() {
        let codes: Vec<&str> = EMPLACEMENTS.iter().map(|row| row.code).collect();
        assert_eq!(codes, ["GTGCAN", "GAPILL", "NALASR", "YAGGUN", "TESLA"]);
        assert!(EMPLACEMENTS[0].siege);
        assert!(EMPLACEMENTS[1..].iter().all(|row| !row.siege));

        let book = compile(
            "[BuildingTypes]\n60=GTGCAN\n61=GAPILL\n62=NALASR\n63=YAGGUN\n64=TESLA\n[GTGCAN]\nPower=-20\nPrimary=Gun\n[GAPILL]\nPrimary=Gun\n[NALASR]\nPrimary=Gun\n[YAGGUN]\nPrimary=Gun\n[TESLA]\nPrimary=Gun\n",
        );
        assert!(book.facts("GTGCAN").is_defense);
        assert!(validates_emplacements(&book));
        let power_cannon =
            compile("[BuildingTypes]\n60=GTGCAN\n[GTGCAN]\nPower=200\nPrimary=Gun\n");
        assert!(!validates_emplacements(&power_cannon));
        let unarmed = compile("[BuildingTypes]\n60=GAPILL\n[GAPILL]\nPower=-10\n");
        assert!(!validates_emplacements(&unarmed));
    }

    #[test]
    fn expanded_code_sets_match_legacy_lists_and_validate() {
        let expected: &[(CodeSet, &[&str])] = &[
            (
                CodeSet::Counters,
                &[
                    "FV", "JUMPJET", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC", "TELE",
                    "MIND", "DISK", "ZEP", "SCHP", "DESO", "DTRUCK", "V3", "BFRT", "CARRIER",
                    "DRED",
                ],
            ),
            (
                CodeSet::Unlocks,
                &[
                    "FV", "JUMPJET", "HARV", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC",
                    "TELE", "MIND", "DISK", "ZEP", "DTRUCK", "V3", "BFRT", "CARRIER", "DRED",
                ],
            ),
            (CodeSet::Army, &["SREF", "YTNK", "DISK"]),
            (CodeSet::SeaDeck, &["AMRADR", "GAAIRC"]),
            (CodeSet::SeaPort, &["GAYARD", "NAYARD", "YAYARD"]),
            (CodeSet::SeaPlanes, &["BEAG", "ORCA"]),
            (CodeSet::SeaTransport, &["LCRF", "SAPC", "YHVR"]),
            (
                CodeSet::SeaFleet,
                &[
                    "DEST", "AEGIS", "DLPH", "CARRIER", "SUB", "HYD", "SQD", "DRED", "BSUB",
                ],
            ),
            (CodeSet::SeaAntiAir, &["FV", "HTK", "YTNK", "GGI", "FLAKT"]),
            (CodeSet::SeaAirRaid, &["DISK", "ZEP", "JUMPJET"]),
            (CodeSet::SeaAirThreat, &["JUMPJET", "DISK", "SCHP"]),
            (CodeSet::SeaEscort, &["AEGIS", "HYD"]),
            (CodeSet::SeaScreen, &["DEST", "SUB", "BSUB"]),
            (CodeSet::SeaCapital, &["CARRIER", "DRED", "BSUB"]),
            (
                CodeSet::SeaWarships,
                &["DEST", "SUB", "BSUB", "CARRIER", "DRED"],
            ),
            (
                CodeSet::SeaSortie,
                &["BEAG", "ORCA", "JUMPJET", "DISK", "ZEP"],
            ),
            (CodeSet::HeavyAir, &["ZEP", "DISK"]),
            (CodeSet::FerryArmor, &["SREF", "TELE"]),
            (CodeSet::FerrySupport, &["FV", "HTK", "YTNK", "V3", "MIND"]),
            (CodeSet::TechBombers, &["BEAG", "ORCA"]),
            (CodeSet::TechAir, &["ZEP", "DISK", "JUMPJET", "CARRIER"]),
            (CodeSet::ScoutExclude, &["MGTK"]),
        ];
        for (set, codes) in expected {
            assert_eq!(code_set(*set), *codes, "{set:?}");
        }
        assert_eq!(RADAR_SITE_CODES, ["GAAIRC", "AMRADR", "NARADR", "NAPSIS"]);
        assert_eq!(tech_ladder(TechLadder::Radar), RADAR_SITE_CODES);
        assert_eq!(tech_ladder(TechLadder::Lab), LAB_CODES);

        assert!(validates_sets(&compile("")));
        let benign: &[(&str, &str)] = &[
            (
                "deck",
                "[BuildingTypes]\n50=GAAIRC\n[GAAIRC]\nFactory=AircraftType\nRadar=yes\n",
            ),
            (
                "port",
                "[BuildingTypes]\n50=GAYARD\n[GAYARD]\nFactory=UnitType\nNaval=yes\n",
            ),
            ("planes", "[AircraftTypes]\n50=BEAG\n[BEAG]\nStrength=200\n"),
            (
                "transport",
                "[VehicleTypes]\n50=LCRF\n[LCRF]\nPassengers=5\nSpeed=6\n",
            ),
            (
                "fleet",
                "[VehicleTypes]\n50=CARRIER\n[CARRIER]\nNaval=yes\nSpeed=6\n",
            ),
            (
                "escort",
                "[VehicleTypes]\n50=AEGIS\n[AEGIS]\nNaval=yes\nSpeed=6\n",
            ),
            ("air", "[VehicleTypes]\n50=DISK\n[DISK]\nSpeed=10\n"),
            ("armor", "[VehicleTypes]\n50=SREF\n[SREF]\nSpeed=6\n"),
            ("scout", "[VehicleTypes]\n50=MGTK\n[MGTK]\nSpeed=8\n"),
        ];
        for (id, ini) in benign {
            assert!(validates_sets(&compile(ini)), "{id}");
        }
        let conflicts: &[(&str, &str)] = &[
            (
                "deck_no_factory",
                "[BuildingTypes]\n50=GAAIRC\n[GAAIRC]\nRadar=yes\n",
            ),
            (
                "port_not_dock",
                "[BuildingTypes]\n50=GAYARD\n[GAYARD]\nPower=10\n",
            ),
            (
                "plane_not_aircraft",
                "[VehicleTypes]\n50=BEAG\n[BEAG]\nSpeed=6\n",
            ),
            (
                "transport_no_seats",
                "[VehicleTypes]\n50=LCRF\n[LCRF]\nSpeed=6\n",
            ),
            (
                "fleet_not_naval",
                "[VehicleTypes]\n50=DEST\n[DEST]\nSpeed=6\n",
            ),
            (
                "counter_is_building",
                "[BuildingTypes]\n50=DESO\n[DESO]\nPower=10\n",
            ),
            (
                "unlock_is_building",
                "[BuildingTypes]\n50=DTRUCK\n[DTRUCK]\nPower=10\n",
            ),
            (
                "army_is_building",
                "[BuildingTypes]\n50=SREF\n[SREF]\nPower=10\n",
            ),
            (
                "bomber_not_aircraft",
                "[VehicleTypes]\n50=ORCA\n[ORCA]\nSpeed=6\n",
            ),
            (
                "tech_air_is_building",
                "[BuildingTypes]\n50=ZEP\n[ZEP]\nPower=10\n",
            ),
            (
                "scout_exclude_is_building",
                "[BuildingTypes]\n50=MGTK\n[MGTK]\nPower=10\n",
            ),
            (
                "ferry_armor_is_building",
                "[BuildingTypes]\n50=TELE\n[TELE]\nPower=10\n",
            ),
            (
                "air_threat_is_building",
                "[BuildingTypes]\n50=SCHP\n[SCHP]\nPower=10\n",
            ),
            (
                "anti_air_is_building",
                "[BuildingTypes]\n50=GGI\n[GGI]\nPower=10\n",
            ),
        ];
        for (id, ini) in conflicts {
            assert!(!validates_sets(&compile(ini)), "{id}");
        }
    }

    #[test]
    fn technology_weight_table_preserves_conditions_and_shares() {
        let shares: &[(ShareStance, [u8; 3])] = &[
            (ShareStance::RushArmor, [2, 7, 2]),
            (ShareStance::Air, [3, 5, 2]),
            (ShareStance::Boom, [3, 2, 6]),
            (ShareStance::Unknown, [4, 3, 3]),
        ];
        for (stance, expected) in shares {
            assert_eq!(share_weights(*stance), *expected, "{stance:?}");
        }
        let premiums: &[(TechPremium, i32)] = &[
            (TechPremium::SingleFactory, 1750),
            (TechPremium::SinglePad, 4900),
            (TechPremium::ExtraPad, 2300),
            (TechPremium::AirBlockerOutage, 4200),
            (TechPremium::AirBlocker, 3200),
            (TechPremium::RoboControl, 3000),
        ];
        for (premium, expected) in premiums {
            assert_eq!(tech_premium(*premium), *expected, "{premium:?}");
        }

        let base = TechContext::default();
        let exposed = TechContext {
            lab: true,
            aa: 1,
            enemy_aircraft: 2,
            ground: 3,
            ..Default::default()
        };
        let hidden = TechContext {
            lab: true,
            aa: 3,
            enemy_aircraft: 2,
            ground: 2,
            ..Default::default()
        };
        let cases: &[(&str, &TechContext, Option<i32>)] = &[
            ("ZEP", &base, Some(1850)),
            ("ZEP", &exposed, Some(5600)),
            ("ZEP", &hidden, Some(4900)),
            ("SREF", &exposed, Some(5500)),
            ("SREF", &hidden, Some(4900)),
            ("MIND", &exposed, Some(4800)),
            ("MIND", &hidden, Some(4400)),
            ("DISK", &exposed, Some(4800)),
            ("DISK", &hidden, Some(4400)),
            ("CARRIER", &base, None),
            (
                "CARRIER",
                &TechContext {
                    naval: 1,
                    ..Default::default()
                },
                Some(3200),
            ),
            (
                "CARRIER",
                &TechContext {
                    enemy_ships: 1,
                    ..Default::default()
                },
                Some(3200),
            ),
            ("AMCV", &base, Some(2550)),
            (
                "AMCV",
                &TechContext {
                    enemy_yard: true,
                    ..Default::default()
                },
                None,
            ),
            ("FLAKT", &base, None),
            (
                "FLAKT",
                &TechContext {
                    air: 1,
                    ..Default::default()
                },
                Some(3250),
            ),
            (
                "FLAKT",
                &TechContext {
                    air: 1,
                    radar: true,
                    ..Default::default()
                },
                Some(4150),
            ),
            ("ORCA", &base, None),
            (
                "ORCA",
                &TechContext {
                    enemy_bombers: 1,
                    ..Default::default()
                },
                Some(4700),
            ),
            (
                "BEAG",
                &TechContext {
                    enemy_bombers: 1,
                    ..Default::default()
                },
                Some(4700),
            ),
            ("JUMPJET", &base, None),
            (
                "JUMPJET",
                &TechContext {
                    owned: true,
                    ..Default::default()
                },
                Some(3050),
            ),
            ("MGTK", &base, None),
            (
                "MGTK",
                &TechContext {
                    lab: true,
                    owned: true,
                    ..Default::default()
                },
                Some(2350),
            ),
            (
                "BFRT",
                &TechContext {
                    lab: true,
                    owned: true,
                    ..Default::default()
                },
                Some(2350),
            ),
            (
                "APOC",
                &TechContext {
                    lab: true,
                    owned: true,
                    ..Default::default()
                },
                Some(2350),
            ),
            (
                "SCHP",
                &TechContext {
                    lab: true,
                    owned: true,
                    ..Default::default()
                },
                Some(2350),
            ),
            (
                "MGTK",
                &TechContext {
                    lab: false,
                    owned: true,
                    ..Default::default()
                },
                None,
            ),
        ];
        for (code, ctx, expected) in cases {
            assert_eq!(tech_weight(code, ctx), *expected, "{code}/{ctx:?}");
        }

        let book = compile(
            "[AircraftTypes]\n50=BEAG\n[VehicleTypes]\n50=ZEP\n51=DISK\n52=FLAKT\n53=AMCV\n[BuildingTypes]\n50=GAROBO\n[GAROBO]\nPower=-20\n",
        );
        assert!(validates_technology(&book));
        let bad_bomber = compile("[BuildingTypes]\n50=BEAG\n[BEAG]\nPower=10\n");
        assert!(!validates_technology(&bad_bomber));
        let bad_air = compile("[BuildingTypes]\n50=ZEP\n[ZEP]\nPower=10\n");
        assert!(!validates_technology(&bad_air));
        let bad_robo_building = compile("[VehicleTypes]\n50=GAROBO\n[GAROBO]\nSpeed=4\n");
        assert!(!validates_technology(&bad_robo_building));
        let bad_robo_unit = compile("[BuildingTypes]\n50=ROBO\n[ROBO]\nPower=10\n");
        assert!(!validates_technology(&bad_robo_unit));

        let ladder = compile(
            "[General]\nPrerequisiteTech=GATECH\n[BuildingTypes]\n50=GAAIRC\n51=GATECH\n[GAAIRC]\nRadar=yes\nFactory=AircraftType\n[GATECH]\nPower=-100\n",
        );
        assert!(validates_ladder(&ladder));
        let bad_radar = compile("[BuildingTypes]\n50=GAAIRC\n[GAAIRC]\nFactory=AircraftType\n");
        assert!(!validates_ladder(&bad_radar));
        let bad_lab = compile(
            "[General]\nPrerequisiteTech=GATECH\n[BuildingTypes]\n51=GATECH\n[GATECH]\nPower=100\n",
        );
        assert!(!validates_ladder(&bad_lab));
    }

    #[test]
    fn extended_code_sets_and_helpers_preserve_legacy_behavior() {
        let expected: &[(CodeSet, &[&str])] = &[
            (CodeSet::Bomb, &["IVAN", "TERROR", "DTRUCK"]),
            (
                CodeSet::Marksman,
                &["SNIPE", "GHOST", "TANY", "BORIS", "VIRUS"],
            ),
            (CodeSet::Ifv, &["FV"]),
            (CodeSet::LedgerUnlocks, &["CCOMAND", "PTROOP", "CIVAN"]),
            (CodeSet::Spy, &["SPY"]),
            (CodeSet::Init, &["INIT"]),
            (
                CodeSet::WatchContacts,
                &["SPY", "SHAD", "PDPLANE", "GHOST", "TANY", "BORA"],
            ),
            (CodeSet::Sentries, &["DOG", "ADOG", "FLAKT", "HTK", "FV"]),
            (
                CodeSet::TrackedCarriers,
                &["HARV", "CMIN", "SMCV", "AMCV", "PCV", "MTNK", "HTNK"],
            ),
            (CodeSet::MainTanks, &["MTNK", "HTNK"]),
            (CodeSet::Projectiles, &["V3ROCKET", "DMISL", "CMISL"]),
            (CodeSet::Paradrop, &["PDPLANE"]),
            (CodeSet::AirTransport, &["SHAD"]),
            (CodeSet::NonCombatAir, &["PDPLANE", "SPYP"]),
            (
                CodeSet::MotionArmor,
                &["SREF", "TELE", "YTNK", "MIND", "FV", "HTK", "BFRT"],
            ),
            (CodeSet::ChronoArmor, &["SREF", "TELE"]),
            (
                CodeSet::RearAntiAir,
                &["FLAKT", "FV", "YTNK", "HTK", "NASAM", "NAFLAK", "YAGGUN"],
            ),
            (
                CodeSet::RearResponders,
                &["E1", "E2", "INIT", "FLAKT", "FV", "YTNK", "HTK"],
            ),
            (CodeSet::TechContact, &["SPY", "GATECH"]),
            (CodeSet::Brute, &["BRUTE"]),
            (CodeSet::NoSale, &["NAINDP", "CATECH01"]),
            (
                CodeSet::ProcurementLine,
                &["MTNK", "HTNK", "LTNK", "APOC", "MGTK", "TTNK", "TNKD"],
            ),
            (
                CodeSet::ProcurementSpecial,
                &[
                    "V3", "DRED", "CARRIER", "BSUB", "SQD", "DRON", "TELE", "MIND", "YURI",
                    "YURIPR", "PTROOP", "SREF", "DISK", "CLEG", "CAOS", "DTRUCK", "SHK", "IVAN",
                    "CIVAN", "TERROR", "DESO", "JUMPJET", "VIRUS", "SNIPE", "BORIS", "TANY",
                    "GHOST", "CCOMAND",
                ],
            ),
            (
                CodeSet::TimingSpike,
                &["SREF", "APOC", "MGTK", "TELE", "BEAG", "ZEP"],
            ),
            (CodeSet::BasicInfantry, &["E1", "E2", "INIT"]),
            (
                CodeSet::ExtensionDefense,
                &["GAPILL", "NALASR", "YAGGUN", "TESLA", "ATESLA", "GTGCAN"],
            ),
            (
                CodeSet::Superweapons,
                &["NAMISL", "NAIRON", "GAWEAT", "GACSPH", "YAPPET", "YAGNTC"],
            ),
            (
                CodeSet::EconomyPower,
                &["GAPOWR", "NAPOWR", "YAPOWR", "NANRCT"],
            ),
        ];
        for (set, codes) in expected {
            assert_eq!(code_set(*set), *codes, "{set:?}");
        }
        assert!(transient("PDPLANE"));
        assert!(transient("V3ROCKET"));
        assert!(transient("DMISL"));
        assert!(transient("CMISL"));
        assert!(!transient("V3"));
        assert_eq!(PARADROP_CODE, "PDPLANE");
        assert_eq!(BRUTE_CODE, "BRUTE");
        assert_eq!(AIRPORT_CODE, "CAAIRP");

        assert_eq!(posture_unit("GGI"), Some(PostureUnit::Ggi));
        assert_eq!(posture_unit("E1"), Some(PostureUnit::Rifle));
        assert_eq!(posture_unit("DESO"), Some(PostureUnit::Deso));
        assert_eq!(posture_unit("INIT"), None);
        assert_eq!(siege_code(), "GTGCAN");
        assert_eq!(
            rear_emplacements().collect::<Vec<_>>(),
            ["GAPILL", "NALASR"]
        );
        assert_eq!(
            barracks_emplacements().collect::<Vec<_>>(),
            [
                ("GAPILE", "GAPILL"),
                ("NAHAND", "NALASR"),
                ("YABRCK", "YAGGUN")
            ]
        );
        assert_eq!(scout_site_priority("CAOILD"), 2800);
        assert_eq!(scout_site_priority("CAAIRP"), 2200);
        assert_eq!(scout_site_priority("CUSTOM"), SCOUT_SITE_DEFAULT);
        assert_eq!(lab_product("GATECH"), Some("SREF"));
        assert_eq!(lab_product("NATECH"), Some("APOC"));
        assert_eq!(lab_product("YATECH"), Some("MIND"));
        assert_eq!(lab_product("CUSTOM"), None);
        assert_eq!(yard_links_for(Faction::Alliance).yard, "GACNST");
        assert_eq!(yard_links_for(Faction::Soviet).worker, "HARV");
        assert_eq!(yard_links_for(Faction::Yuri).refinery, "YAREFN");
        assert_eq!(producer("GAPILE"), Some(("E1", "infantry", Kind::Barracks)));
        assert_eq!(
            producer("YABRCK"),
            Some(("INIT", "infantry", Kind::Barracks))
        );
        assert_eq!(producer("NAHAND"), Some(("E2", "infantry", Kind::Barracks)));
        assert_eq!(producer("GAWEAP"), Some(("MTNK", "vehicle", Kind::Factory)));
        assert_eq!(producer("NAWEAP"), Some(("HTNK", "vehicle", Kind::Factory)));
        assert_eq!(producer("YAWEAP"), Some(("LTNK", "vehicle", Kind::Factory)));
        assert_eq!(producer("CUSTOM"), None);

        let book = compile(
            "[General]\nPrerequisiteTech=GATECH\n\
             [InfantryTypes]\n10=IVAN\n11=BRUTE\n12=SPY\n13=E1\n14=E2\n15=INIT\n16=GGI\n17=DESO\n18=DOG\n\
             [VehicleTypes]\n10=FV\n11=MTNK\n12=HTNK\n13=SREF\n14=V3ROCKET\n15=HARV\n16=SHAD\n17=SMIN\n\
             [BuildingTypes]\n10=GATECH\n11=GAPILE\n12=NAHAND\n13=YABRCK\n14=GAPILL\n15=NALASR\n16=YAGGUN\n17=NAINDP\n18=CAAIRP\n19=CAOILD\n20=GAPOWR\n21=NAMISL\n\
             [SPY]\nAgent=yes\nInfiltrate=yes\n\
             [E1]\nDeployer=yes\nDeployFire=yes\n\
             [GGI]\nDeployer=yes\nDeployFire=yes\n\
             [DESO]\nDeployer=yes\nDeployFire=yes\n\
             [SHAD]\nPassengers=5\n\
             [GATECH]\nPower=-100\n\
             [GAPILE]\nFactory=InfantryType\n\
             [NAHAND]\nFactory=InfantryType\n\
             [YABRCK]\nFactory=InfantryType\n\
             [GAPILL]\nPrimary=Gun\n\
             [NALASR]\nPrimary=Gun\n\
             [YAGGUN]\nPrimary=Gun\n\
             [CAAIRP]\nCapturable=yes\n\
             [CAOILD]\nCapturable=yes\n\
             [GAPOWR]\nPower=150\n\
             [NAMISL]\nSuperWeapon=NukeSpecial\n",
        );
        assert!(validates_sets(&book));
        assert!(validates_posture(&book));
        assert!(validates_scout_sites(&book));
        assert!(validates_lab_products(&book));
        assert!(validates_emplacements(&book));

        let set_conflicts: &[(&str, &str)] = &[
            (
                "brute_vehicle",
                "[VehicleTypes]\n50=BRUTE\n[BRUTE]\nSpeed=4\n",
            ),
            (
                "air_transport_no_seats",
                "[VehicleTypes]\n50=SHAD\n[SHAD]\nSpeed=4\n",
            ),
            (
                "tech_contact_not_lab",
                "[BuildingTypes]\n50=GATECH\n[GATECH]\nPower=10\n",
            ),
            (
                "no_sale_vehicle",
                "[VehicleTypes]\n50=NAINDP\n[NAINDP]\nSpeed=4\n",
            ),
            (
                "rear_aa_unarmed",
                "[BuildingTypes]\n50=YAGGUN\n[YAGGUN]\nPower=-10\n",
            ),
            (
                "basic_infantry_building",
                "[BuildingTypes]\n50=E1\n[E1]\nPower=10\n",
            ),
            (
                "paradrop_building",
                "[BuildingTypes]\n50=PDPLANE\n[PDPLANE]\nPower=10\n",
            ),
        ];
        for (id, ini) in set_conflicts {
            assert!(!validates_sets(&compile(ini)), "{id}");
        }
        type RowCheck = fn(&Book) -> bool;
        let row_conflicts: &[(&str, RowCheck)] = &[
            ("posture_not_deployer", validates_posture),
            ("scout_site_unit", validates_scout_sites),
            ("lab_product_building", validates_lab_products),
            ("emplacement_barracks", validates_emplacements),
        ];
        let fixtures: &[(&str, &str)] = &[
            (
                "posture_not_deployer",
                "[InfantryTypes]\n50=E1\n[E1]\nSpeed=4\n",
            ),
            (
                "scout_site_unit",
                "[VehicleTypes]\n50=CAAIRP\n[CAAIRP]\nSpeed=4\n",
            ),
            (
                "lab_product_building",
                "[BuildingTypes]\n50=SREF\n[SREF]\nPower=10\n",
            ),
            (
                "emplacement_barracks",
                "[BuildingTypes]\n50=GAPILL\n51=GAPILE\n[GAPILL]\nPrimary=Gun\n[GAPILE]\nPower=10\n",
            ),
        ];
        for ((_, check), (id, ini)) in row_conflicts.iter().zip(fixtures) {
            assert!(!check(&compile(ini)), "{id}");
        }
    }
}
