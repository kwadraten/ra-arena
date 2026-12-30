//! Rules-derived type catalog. Facts are static priors compiled from the
//! loaded rule layers; they never grant a build right or target permission.
//! Unknown codes and fallback books report the documented unknown defaults.
use super::*;

/// Building category. Units report `Kind::Other`; their category lives in
/// `Role` and `Lane`. A building matches the first applicable rule in the
/// documented precedence order and keeps its capabilities as separate flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Kind {
    /// Construction yard: building with `ConstructionYard=yes`,
    /// `Factory=BuildingType`, or the target of a configured base unit
    /// deployment.
    ConYard,
    /// Power plant: building with positive `Power`.
    Power,
    /// Refinery: a single unloading point or the deployed crew mine.
    /// Use `Book::deposits_at` to check where a hauler can unload.
    Refinery,
    /// Infantry producer: building with `Factory=InfantryType`.
    Barracks,
    /// Vehicle producer: building with `Factory=UnitType` (land) or
    /// `WeaponsFactory=yes`, unless its factory lane is naval.
    Factory,
    /// Radar building: building with `Radar=yes`.
    Radar,
    /// Technology lab: building listed in the `TECH` prerequisite group.
    Lab,
    /// Repair depot: building with `UnitRepair=yes`.
    Repair,
    /// Defense structure: building not matched above that carries a weapon
    /// slot with positive base damage or a spawner.
    Defense,
    /// Naval producer: building with `Factory=UnitType` and `Naval=yes`.
    Dock,
    /// Superweapon structure: building with a `SuperWeapon`/`SuperWeapon2`.
    Superweapon,
    /// Income structure that is not capturable (`ProduceCashAmount` or
    /// `ProduceCashStartup`), or another economy building.
    Economy,
    /// Capturable income structure (`ProduceCashAmount`/`ProduceCashStartup`
    /// with `Capturable=yes`).
    Oil,
    /// Non-building, or a building without a more specific rule.
    #[default]
    Other,
}

/// Tactical role prior. Only roles with an unambiguous rule are derived;
/// buildings stay `Role::Unknown`; use `Kind` and the capability flags for
/// buildings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Role {
    /// Mobile construction vehicle: a configured base unit or a unit mapped
    /// to a construction yard by deployment.
    Mcv,
    /// Harvester or miner: `Harvester=yes`, a configured `Dock=`, or a mine
    /// crew host.
    Miner,
    /// `Engineer=yes`.
    Engineer,
    /// `Agent=yes` and `Infiltrate=yes`.
    Spy,
    /// Positive `Passengers` capacity.
    Transport,
    /// Aircraft registration or an air locomotion flag.
    Aircraft,
    /// `Naval=yes` outside the building lane.
    Naval,
    /// Vehicle-lane ground attacker with positive damage on its primary
    /// slot and no special-effect-only weapon.
    Tank,
    /// Air-only primary slot (`AA=yes`, `AG=no`) with positive damage.
    Aa,
    #[default]
    Unknown,
}

/// Domain a type belongs to, or the production lane a building offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Lane {
    Building,
    Infantry,
    Vehicle,
    Naval,
    Aircraft,
    #[default]
    Unknown,
}

/// Static type facts derived from the rule layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeFacts {
    /// Registration list name, e.g. `"VehicleTypes"`, or `""` when unknown.
    pub registered: &'static str,
    pub kind: Kind,
    pub role: Role,
    /// The type's own domain, derived from its registration list and, for
    /// vehicles, `Naval=yes`.
    pub lane: Lane,
    /// Production lane from `Stats::factory` for buildings, else `Unknown`.
    pub produces: Lane,
    pub is_building: bool,
    pub is_defense: bool,
    /// Any non-ignored primary, secondary or deployed slot with an
    /// anti-air projectile, positive damage and positive range.
    pub is_aa: bool,
    pub is_mcv: bool,
    pub is_harvester: bool,
    pub is_engineer: bool,
    pub is_spy: bool,
    pub is_transport: bool,
    pub is_superweapon: bool,
    /// Capturable building with a technology or ownership value.
    pub is_tech_site: bool,
    pub is_capturable: bool,
    pub is_powered_defense: bool,
    /// Refinery, oil or other income building.
    pub is_economy: bool,
    /// Rule-derived special mechanics. Overrides in knowledge.rs must agree
    /// with these facts; code names never grant a capability on their own.
    pub crush: bool,
    pub omni_crush: bool,
    pub crushable: bool,
    pub omni_resistant: bool,
    pub drainable: bool,
    pub strikeable: bool,
    pub deployer: bool,
    pub deployed_fire: bool,
    pub airstrike: bool,
    pub airstrike_team: i32,
    pub airstrike_recharge: i32,
    pub electric_assault: bool,
    pub drain: bool,
    pub bomb_disarm: bool,
    pub makes_disguise: bool,
    pub limbo_launch: bool,
    pub sensors_sight: i32,
    pub gunner: bool,
    pub open_top: bool,
    pub seats: i32,
    pub is_crew_carrier: bool,
}

const UNKNOWN_FACTS: TypeFacts = TypeFacts {
    registered: "",
    kind: Kind::Other,
    role: Role::Unknown,
    lane: Lane::Unknown,
    produces: Lane::Unknown,
    is_building: false,
    is_defense: false,
    is_aa: false,
    is_mcv: false,
    is_harvester: false,
    is_engineer: false,
    is_spy: false,
    is_transport: false,
    is_superweapon: false,
    is_tech_site: false,
    is_capturable: false,
    is_powered_defense: false,
    is_economy: false,
    crush: false,
    omni_crush: false,
    crushable: false,
    omni_resistant: false,
    drainable: false,
    strikeable: false,
    deployer: false,
    deployed_fire: false,
    airstrike: false,
    airstrike_team: 0,
    airstrike_recharge: 0,
    electric_assault: false,
    drain: false,
    bomb_disarm: false,
    makes_disguise: false,
    limbo_launch: false,
    sensors_sight: 0,
    gunner: false,
    open_top: false,
    seats: 0,
    is_crew_carrier: false,
};

impl Default for TypeFacts {
    fn default() -> Self {
        UNKNOWN_FACTS
    }
}

/// Deterministic type catalog indexed by registered code, kind and role.
/// `Catalog::fallback()` and `Catalog::default()` describe a book without
/// loaded rules using Buro's own minimal fallback table. They do not invent
/// retail statistics or membership, and a compiled catalog never inherits
/// fallback entries.
pub struct Catalog {
    types: BTreeMap<String, TypeFacts>,
    by_kind: BTreeMap<Kind, Vec<String>>,
    by_role: BTreeMap<Role, Vec<String>>,
    rules_loaded: bool,
}

fn lane_of(registered: &str, s: &Stats) -> Lane {
    match registered {
        "BuildingTypes" => Lane::Building,
        "InfantryTypes" => Lane::Infantry,
        "VehicleTypes" if s.naval => Lane::Naval,
        "VehicleTypes" => Lane::Vehicle,
        "AircraftTypes" => Lane::Aircraft,
        _ => Lane::Unknown,
    }
}

fn lane_from_factory(factory: &str) -> Lane {
    match factory {
        "building" => Lane::Building,
        "infantry" => Lane::Infantry,
        "vehicle" => Lane::Vehicle,
        "naval" => Lane::Naval,
        "aircraft" => Lane::Aircraft,
        _ => Lane::Unknown,
    }
}

/// A slot the engine can actually use for a weapon or payload.
fn active_slot(slot: Slot) -> bool {
    !slot.unused && (slot.base > 0 || slot.spawner)
}

fn armed(s: &Stats) -> bool {
    [s.primary, s.secondary, s.deployed]
        .into_iter()
        .any(active_slot)
}

fn anti_air(s: &Stats) -> bool {
    [s.primary, s.secondary, s.deployed]
        .into_iter()
        .any(|slot| !slot.unused && slot.air && slot.base > 0 && slot.range > 0)
}

/// An air-only primary gun is treated as a dedicated anti-air unit. A mixed
/// gun keeps its ground role and only sets `is_aa`.
fn dedicated_aa(s: &Stats) -> bool {
    let p = s.primary;
    !p.unused && p.air && !p.ground && p.base > 0 && p.range > 0
}

/// A direct-damage ground primary. Control, parasite and other special
/// effects stay `Role::Unknown` even when they carry positive damage.
fn ground_attacker(s: &Stats) -> bool {
    let p = s.primary;
    !p.unused && p.ground && p.base > 0 && p.effect == Effect::Damage
}

fn facts_for(code: &str, entry: &Entry, registered: &'static str, book: &Book) -> TypeFacts {
    let s = &entry.levels[0];
    let building = s.building;
    let lane = lane_of(registered, s);
    let produces = if building {
        lane_from_factory(s.factory)
    } else {
        Lane::Unknown
    };
    let is_mcv = book.yard_for(code).is_some() || book.base_unit(code);
    let is_harvester =
        s.mode.harvester || !entry.deposit_at.is_empty() || book.mine_crew(code).is_some();
    let is_aa = anti_air(s);
    let is_superweapon = building && !entry.specials.is_empty();
    let is_capturable = s.capturable;
    let is_tech_site = building && s.capturable;
    let yard_target = book.yards.values().any(|yard| yard == code);
    // Specific building functions take precedence over the generic defense
    // rule. Naval factory detection precedes WeaponsFactory so a naval yard
    // is not mistaken for a vehicle factory.
    let kind = if !building {
        Kind::Other
    } else if s.construction_yard || s.factory == "building" || yard_target {
        Kind::ConYard
    } else if s.power > 0 {
        Kind::Power
    } else if entry.accepts_cargo || book.mine_host(code) {
        Kind::Refinery
    } else if s.factory == "infantry" {
        Kind::Barracks
    } else if s.factory == "naval" {
        Kind::Dock
    } else if s.factory == "vehicle" || s.vehicle_bay {
        Kind::Factory
    } else if s.mode.radar {
        Kind::Radar
    } else if book.groups.meets("TECH", code) {
        Kind::Lab
    } else if s.repair {
        Kind::Repair
    } else if is_superweapon {
        Kind::Superweapon
    } else if s.income > 0 || s.startup > 0 {
        if s.capturable {
            Kind::Oil
        } else {
            Kind::Economy
        }
    } else if armed(s) {
        Kind::Defense
    } else {
        Kind::Other
    };
    let is_defense = kind == Kind::Defense;
    let is_powered_defense = is_defense && s.powered;
    let is_economy = matches!(kind, Kind::Refinery | Kind::Oil | Kind::Economy);
    let airstrike = s.airstrike();
    let drain = s.drain();
    let electric_assault = s.electric_assault();
    let bomb_disarm = s.bomb_disarm();
    let makes_disguise = s.makes_disguise();
    let limbo_launch = s.limbo_launch();
    let open_top = s.open_topped();
    let crew_carrier = !building && s.seats > 0 && !s.naval && !s.air && !s.aircraft;
    let role = if building {
        Role::Unknown
    } else if is_mcv {
        Role::Mcv
    } else if is_harvester {
        Role::Miner
    } else if s.engineer {
        Role::Engineer
    } else if s.spy {
        Role::Spy
    } else if s.seats > 0 {
        Role::Transport
    } else if s.aircraft || s.air {
        Role::Aircraft
    } else if s.naval {
        Role::Naval
    } else if dedicated_aa(s) {
        Role::Aa
    } else if lane == Lane::Vehicle && ground_attacker(s) {
        Role::Tank
    } else {
        Role::Unknown
    };
    TypeFacts {
        registered,
        kind,
        role,
        lane,
        produces,
        is_building: building,
        is_defense,
        is_aa,
        is_mcv,
        is_harvester,
        is_engineer: s.engineer,
        is_spy: s.spy,
        is_transport: s.seats > 0,
        is_superweapon,
        is_tech_site,
        is_capturable,
        is_powered_defense,
        is_economy,
        crush: s.crush,
        omni_crush: s.omni_crush,
        crushable: s.crushable,
        omni_resistant: s.omni_crush_resistant,
        drainable: s.drainable(),
        strikeable: s.strikeable(),
        deployer: s.deployer,
        deployed_fire: s.deployer && (s.deploy_fire || active_slot(s.deployed)),
        airstrike,
        airstrike_team: s.airstrike_team.max(i32::from(airstrike)),
        airstrike_recharge: s.airstrike_recharge,
        electric_assault,
        drain,
        bomb_disarm,
        makes_disguise,
        limbo_launch,
        sensors_sight: s.sensors_sight,
        gunner: s.gunner,
        open_top,
        seats: s.seats,
        is_crew_carrier: crew_carrier,
    }
}

impl Default for Catalog {
    fn default() -> Self {
        Self::fallback()
    }
}

impl Catalog {
    fn empty() -> Self {
        Self {
            types: BTreeMap::new(),
            by_kind: BTreeMap::new(),
            by_role: BTreeMap::new(),
            rules_loaded: false,
        }
    }

    /// Documented minimal catalog for books without loaded rules. Driven by
    /// the same typed no-rules prior table as the fallback `Stats` profile;
    /// it contains no retail statistics and is never inherited by a compiled
    /// rules catalog.
    pub fn fallback() -> Self {
        let mut catalog = Self::empty();
        for (code, kind, role, powered) in super::fallback::catalog_rows() {
            let building = kind != Kind::Other;
            let facts = TypeFacts {
                registered: "",
                kind,
                role,
                lane: if building {
                    Lane::Building
                } else if matches!(role, Role::Engineer | Role::Spy) {
                    Lane::Infantry
                } else {
                    Lane::Vehicle
                },
                produces: match kind {
                    Kind::Barracks => Lane::Infantry,
                    Kind::Factory => Lane::Vehicle,
                    _ => Lane::Unknown,
                },
                is_building: building,
                is_defense: kind == Kind::Defense,
                is_aa: false,
                is_mcv: role == Role::Mcv,
                is_harvester: role == Role::Miner,
                is_engineer: role == Role::Engineer,
                is_spy: role == Role::Spy,
                is_transport: false,
                is_superweapon: kind == Kind::Superweapon,
                is_tech_site: kind == Kind::Oil,
                is_capturable: kind == Kind::Oil,
                is_powered_defense: kind == Kind::Defense && powered,
                is_economy: matches!(kind, Kind::Refinery | Kind::Oil | Kind::Economy),
                crush: false,
                omni_crush: false,
                crushable: false,
                omni_resistant: false,
                drainable: false,
                strikeable: false,
                deployer: false,
                deployed_fire: false,
                airstrike: false,
                airstrike_team: 0,
                airstrike_recharge: 0,
                electric_assault: false,
                drain: false,
                bomb_disarm: false,
                makes_disguise: false,
                limbo_launch: false,
                sensors_sight: 0,
                gunner: false,
                open_top: false,
                seats: 0,
                is_crew_carrier: false,
            };
            catalog.types.insert(code.to_owned(), facts);
        }
        for (code, facts) in &catalog.types {
            catalog
                .by_kind
                .entry(facts.kind)
                .or_default()
                .push(code.clone());
            catalog
                .by_role
                .entry(facts.role)
                .or_default()
                .push(code.clone());
        }
        catalog
    }

    /// Documented defaults for missing codes: `Kind::Other`, `Role::Unknown`,
    /// unknown lanes, empty registration name and all flags false.
    #[cfg(test)]
    pub fn unknown_facts() -> &'static TypeFacts {
        &UNKNOWN_FACTS
    }

    /// Derive every registered entry. Called once at the end of
    /// `Book::compile`, after entries, groups, yards and crews exist.
    pub(super) fn build(book: &Book) -> Self {
        let mut catalog = Self {
            rules_loaded: true,
            ..Self::empty()
        };
        for (code, entry) in &book.entries {
            let registered = book.registered.get(code).copied().unwrap_or("");
            let facts = facts_for(code, entry, registered, book);
            catalog.types.insert(code.clone(), facts);
            catalog
                .by_kind
                .entry(facts.kind)
                .or_default()
                .push(code.clone());
            catalog
                .by_role
                .entry(facts.role)
                .or_default()
                .push(code.clone());
        }
        catalog
    }

    pub fn facts(&self, code: &str) -> &TypeFacts {
        self.types.get(code).unwrap_or(&UNKNOWN_FACTS)
    }

    pub fn kind(&self, code: &str) -> Kind {
        self.facts(code).kind
    }

    pub fn role(&self, code: &str) -> Role {
        self.facts(code).role
    }

    #[cfg(test)]
    pub fn is_kind(&self, code: &str, kind: Kind) -> bool {
        self.kind(code) == kind
    }

    pub fn has_role(&self, code: &str, role: Role) -> bool {
        self.role(code) == role
    }

    #[cfg(test)]
    pub fn known(&self, code: &str) -> bool {
        self.types.contains_key(code)
    }

    pub fn rules_loaded(&self) -> bool {
        self.rules_loaded
    }

    pub fn codes_for_kind(&self, kind: Kind) -> &[String] {
        self.by_kind.get(&kind).map_or(&[], Vec::as_slice)
    }

    pub fn codes_for_role(&self, role: Role) -> &[String] {
        self.by_role.get(&role).map_or(&[], Vec::as_slice)
    }

    pub fn codes_where(&self, predicate: impl Fn(&TypeFacts) -> bool) -> Vec<&str> {
        self.types
            .iter()
            .filter_map(|(code, facts)| predicate(facts).then_some(code.as_str()))
            .collect()
    }
}

impl Book {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn kind(&self, code: &str) -> Kind {
        self.catalog.kind(code)
    }

    pub fn role(&self, code: &str) -> Role {
        self.catalog.role(code)
    }

    pub fn has_role(&self, code: &str, role: Role) -> bool {
        self.catalog.has_role(code, role)
    }

    pub fn codes_of_kind(&self, kind: Kind) -> &[String] {
        self.catalog.codes_for_kind(kind)
    }

    pub fn codes_of_role(&self, role: Role) -> &[String] {
        self.catalog.codes_for_role(role)
    }

    pub fn facts(&self, code: &str) -> &TypeFacts {
        self.catalog.facts(code)
    }

    pub fn codes_where(&self, predicate: impl Fn(&TypeFacts) -> bool) -> Vec<&str> {
        self.catalog.codes_where(predicate)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::compile;
    use super::*;

    const SYNTHETIC: &str = r#"
[General]
PrerequisiteTech=LABX
BaseUnit=MCV
[VehicleTypes]
10=MCV
11=MINER
12=TANK
13=AAV
14=TPT
15=NAVAL
16=ENGV
[InfantryTypes]
10=AGENT
11=RIFLE
[AircraftTypes]
10=JET
[BuildingTypes]
10=YARD
11=POWR
12=REF
13=BARR
14=FACT
15=DOCK
16=RADAR
17=LABX
18=FIX
19=SUPER
20=TURRET
21=AAX
22=CAPT
23=PAY
24=OILX
25=SPAWN
[YARD]
ConstructionYard=yes
[POWR]
Power=150
[REF]
DockUnload=yes
NumberOfDocks=1
[BARR]
Factory=InfantryType
[FACT]
Factory=UnitType
[DOCK]
Factory=UnitType
Naval=yes
[RADAR]
Radar=yes
Power=-50
[LABX]
Power=-100
[FIX]
UnitRepair=yes
[SUPER]
SuperWeapon=NukeSpecial
[TURRET]
Power=-20
Primary=Gun
[AAX]
Powered=yes
Power=-50
Primary=Flak
[CAPT]
Capturable=yes
[PAY]
ProduceCashAmount=25
[OILX]
ProduceCashAmount=20
Capturable=yes
[SPAWN]
Primary=Make
[Make]
Damage=0
Spawner=yes
[MCV]
DeploysInto=YARD
Speed=4
[MINER]
Harvester=yes
Dock=REF
[HARV]
Harvester=yes
Dock=REF
[TANK]
Speed=6
Primary=Gun
Owner=Americans, British
[AAV]
Primary=Flak
[TPT]
Passengers=2
SizeLimit=2
[NAVAL]
Naval=yes
Speed=4
[ENGV]
Engineer=yes
[AGENT]
Agent=yes
Infiltrate=yes
Primary=Gun
[RIFLE]
Primary=Gun
[JET]
Strength=50
"#;

    #[test]
    fn kind_role_lane_and_produces_follow_the_documented_order() {
        let b = compile(SYNTHETIC);
        let cases: &[(&str, &str, Kind, Role, Lane, Lane)] = &[
            (
                "yard",
                "YARD",
                Kind::ConYard,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "power",
                "POWR",
                Kind::Power,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "refinery",
                "REF",
                Kind::Refinery,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "barracks",
                "BARR",
                Kind::Barracks,
                Role::Unknown,
                Lane::Building,
                Lane::Infantry,
            ),
            (
                "factory",
                "FACT",
                Kind::Factory,
                Role::Unknown,
                Lane::Building,
                Lane::Vehicle,
            ),
            (
                "dock",
                "DOCK",
                Kind::Dock,
                Role::Unknown,
                Lane::Building,
                Lane::Naval,
            ),
            (
                "radar",
                "RADAR",
                Kind::Radar,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "lab",
                "LABX",
                Kind::Lab,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "repair",
                "FIX",
                Kind::Repair,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "superweapon",
                "SUPER",
                Kind::Superweapon,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "defense",
                "TURRET",
                Kind::Defense,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "powered_aa",
                "AAX",
                Kind::Defense,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "capturable",
                "CAPT",
                Kind::Other,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "economy",
                "PAY",
                Kind::Economy,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "oil",
                "OILX",
                Kind::Oil,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "spawner_defense",
                "SPAWN",
                Kind::Defense,
                Role::Unknown,
                Lane::Building,
                Lane::Unknown,
            ),
            (
                "mcv",
                "MCV",
                Kind::Other,
                Role::Mcv,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "miner",
                "MINER",
                Kind::Other,
                Role::Miner,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "tank",
                "TANK",
                Kind::Other,
                Role::Tank,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "aa_vehicle",
                "AAV",
                Kind::Other,
                Role::Aa,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "transport",
                "TPT",
                Kind::Other,
                Role::Transport,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "naval",
                "NAVAL",
                Kind::Other,
                Role::Naval,
                Lane::Naval,
                Lane::Unknown,
            ),
            (
                "engineer",
                "ENGV",
                Kind::Other,
                Role::Engineer,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "spy",
                "AGENT",
                Kind::Other,
                Role::Spy,
                Lane::Infantry,
                Lane::Unknown,
            ),
            (
                "infantry",
                "RIFLE",
                Kind::Other,
                Role::Unknown,
                Lane::Infantry,
                Lane::Unknown,
            ),
            (
                "aircraft",
                "JET",
                Kind::Other,
                Role::Aircraft,
                Lane::Aircraft,
                Lane::Unknown,
            ),
            (
                "base_harvester",
                "HARV",
                Kind::Other,
                Role::Miner,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "mixed_aa_tank",
                "APOC",
                Kind::Other,
                Role::Tank,
                Lane::Vehicle,
                Lane::Unknown,
            ),
            (
                "parasite_only",
                "DRON",
                Kind::Other,
                Role::Unknown,
                Lane::Vehicle,
                Lane::Unknown,
            ),
        ];
        for (id, code, kind, role, lane, produces) in cases {
            let f = b.catalog().facts(code);
            assert_eq!(f.kind, *kind, "{id}/{code}: kind");
            assert_eq!(f.role, *role, "{id}/{code}: role");
            assert_eq!(f.lane, *lane, "{id}/{code}: lane");
            assert_eq!(f.produces, *produces, "{id}/{code}: produces");
            assert_eq!(b.kind(code), *kind, "{id}/{code}: Book::kind");
            assert_eq!(b.role(code), *role, "{id}/{code}: Book::role");
            assert!(b.has_role(code, *role), "{id}/{code}: Book::has_role");
            assert!(b.catalog().known(code), "{id}/{code}: known");
        }
        assert_eq!(b.catalog().facts("TANK").registered, "VehicleTypes");
        assert_eq!(b.catalog().facts("AGENT").registered, "InfantryTypes");
        assert_eq!(b.catalog().facts("JET").registered, "AircraftTypes");
        assert_eq!(b.catalog().facts("YARD").registered, "BuildingTypes");
    }

    #[test]
    fn capability_flags_are_independent_of_kind_and_role() {
        let b = compile(SYNTHETIC);
        // building, defense, aa, mcv, harvester, engineer, spy, transport,
        // superweapon, tech_site, capturable, powered_defense, economy
        let cases: &[(&str, &str, [bool; 13])] = &[
            (
                "yard",
                "YARD",
                [
                    true, false, false, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "refinery",
                "REF",
                [
                    true, false, false, false, false, false, false, false, false, false, false,
                    false, true,
                ],
            ),
            (
                "superweapon",
                "SUPER",
                [
                    true, false, false, false, false, false, false, false, true, false, false,
                    false, false,
                ],
            ),
            (
                "turret",
                "TURRET",
                [
                    true, true, false, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "powered_aa_defense",
                "AAX",
                [
                    true, true, true, false, false, false, false, false, false, false, false, true,
                    false,
                ],
            ),
            (
                "capturable",
                "CAPT",
                [
                    true, false, false, false, false, false, false, false, false, true, true,
                    false, false,
                ],
            ),
            (
                "economy",
                "PAY",
                [
                    true, false, false, false, false, false, false, false, false, false, false,
                    false, true,
                ],
            ),
            (
                "oil",
                "OILX",
                [
                    true, false, false, false, false, false, false, false, false, true, true,
                    false, true,
                ],
            ),
            (
                "spawner_defense",
                "SPAWN",
                [
                    true, true, false, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "mcv",
                "MCV",
                [
                    false, false, false, true, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "miner",
                "MINER",
                [
                    false, false, false, false, true, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "engineer",
                "ENGV",
                [
                    false, false, false, false, false, true, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "spy",
                "AGENT",
                [
                    false, false, false, false, false, false, true, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "transport",
                "TPT",
                [
                    false, false, false, false, false, false, false, true, false, false, false,
                    false, false,
                ],
            ),
            (
                "aa_vehicle",
                "AAV",
                [
                    false, false, true, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "mixed_aa_tank",
                "APOC",
                [
                    false, false, true, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "tank",
                "TANK",
                [
                    false, false, false, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
            (
                "parasite_only",
                "DRON",
                [
                    false, false, false, false, false, false, false, false, false, false, false,
                    false, false,
                ],
            ),
        ];
        for (id, code, flags) in cases {
            let [
                building,
                defense,
                aa,
                mcv,
                harvester,
                engineer,
                spy,
                transport,
                superweapon,
                tech_site,
                capturable,
                powered_defense,
                economy,
            ] = *flags;
            let f = b.catalog().facts(code);
            assert_eq!(f.is_building, building, "{id}/{code}: is_building");
            assert_eq!(f.is_defense, defense, "{id}/{code}: is_defense");
            assert_eq!(f.is_aa, aa, "{id}/{code}: is_aa");
            assert_eq!(f.is_mcv, mcv, "{id}/{code}: is_mcv");
            assert_eq!(f.is_harvester, harvester, "{id}/{code}: is_harvester");
            assert_eq!(f.is_engineer, engineer, "{id}/{code}: is_engineer");
            assert_eq!(f.is_spy, spy, "{id}/{code}: is_spy");
            assert_eq!(f.is_transport, transport, "{id}/{code}: is_transport");
            assert_eq!(f.is_superweapon, superweapon, "{id}/{code}: is_superweapon");
            assert_eq!(f.is_tech_site, tech_site, "{id}/{code}: is_tech_site");
            assert_eq!(f.is_capturable, capturable, "{id}/{code}: is_capturable");
            assert_eq!(
                f.is_powered_defense, powered_defense,
                "{id}/{code}: is_powered_defense"
            );
            assert_eq!(f.is_economy, economy, "{id}/{code}: is_economy");
        }
        // The base passenger carrier is a transport prerequisite too.
        assert!(b.catalog().facts("FV").is_transport);
        assert!(b.catalog().is_kind("OILX", Kind::Oil));
        assert!(!b.catalog().is_kind("CAPT", Kind::Oil));
    }

    #[test]
    fn kind_and_role_indexes_are_sorted_and_complete() {
        let b = compile(SYNTHETIC);
        let names = |codes: &[String]| codes.to_vec();
        assert_eq!(
            names(b.codes_of_kind(Kind::ConYard)),
            vec!["YARD".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Power)),
            vec!["PLANT".to_owned(), "POWR".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Barracks)),
            vec!["BARR".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Factory)),
            vec!["FACT".to_owned()]
        );
        assert_eq!(names(b.codes_of_kind(Kind::Dock)), vec!["DOCK".to_owned()]);
        assert_eq!(
            names(b.codes_of_kind(Kind::Refinery)),
            vec!["REF".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Radar)),
            vec!["RADAR".to_owned()]
        );
        assert_eq!(names(b.codes_of_kind(Kind::Lab)), vec!["LABX".to_owned()]);
        assert_eq!(names(b.codes_of_kind(Kind::Repair)), vec!["FIX".to_owned()]);
        assert_eq!(
            names(b.codes_of_kind(Kind::Superweapon)),
            vec!["SUPER".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Defense)),
            vec!["AAX".to_owned(), "SPAWN".to_owned(), "TURRET".to_owned()]
        );
        assert_eq!(
            names(b.codes_of_kind(Kind::Economy)),
            vec!["PAY".to_owned()]
        );
        assert_eq!(names(b.codes_of_kind(Kind::Oil)), vec!["OILX".to_owned()]);
        assert!(
            b.codes_of_kind(Kind::Other)
                .iter()
                .any(|code| code == "CAPT")
        );
        assert!(
            b.codes_of_kind(Kind::Other)
                .iter()
                .any(|code| code == "TANK")
        );

        assert_eq!(
            names(b.catalog().codes_for_role(Role::Mcv)),
            vec!["MCV".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Tank)),
            vec!["APOC".to_owned(), "TANK".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Miner)),
            vec!["HARV".to_owned(), "MINER".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Spy)),
            vec!["AGENT".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Engineer)),
            vec!["ENGV".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Aa)),
            vec!["AAV".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Naval)),
            vec!["NAVAL".to_owned()]
        );
        assert_eq!(
            names(b.catalog().codes_for_role(Role::Aircraft)),
            vec!["A".to_owned(), "JET".to_owned()]
        );
        let listed_kinds: usize = [
            Kind::ConYard,
            Kind::Power,
            Kind::Refinery,
            Kind::Barracks,
            Kind::Factory,
            Kind::Radar,
            Kind::Lab,
            Kind::Repair,
            Kind::Defense,
            Kind::Dock,
            Kind::Superweapon,
            Kind::Economy,
            Kind::Oil,
            Kind::Other,
        ]
        .iter()
        .map(|kind| b.codes_of_kind(*kind).len())
        .sum();
        assert_eq!(listed_kinds, count_entries(&b));
    }

    fn count_entries(b: &Book) -> usize {
        // Every compiled entry belongs to exactly one kind and one role.
        let roles = [
            Role::Mcv,
            Role::Miner,
            Role::Engineer,
            Role::Spy,
            Role::Transport,
            Role::Aircraft,
            Role::Naval,
            Role::Tank,
            Role::Aa,
            Role::Unknown,
        ];
        roles
            .iter()
            .map(|role| b.catalog().codes_for_role(*role).len())
            .sum()
    }

    #[test]
    fn unknown_and_fallback_books_report_documented_defaults() {
        // Book::default() uses Buro's own minimal fallback categories.
        let book = Book::default();
        assert!(!book.catalog().rules_loaded());
        assert!(!book.catalog().known("APOC"));
        assert_eq!(book.kind("APOC"), Kind::Other);
        assert_eq!(book.role("APOC"), Role::Unknown);
        assert!(!book.has_role("APOC", Role::Tank));
        assert_eq!(
            book.codes_of_kind(Kind::ConYard),
            &[
                "GACNST".to_owned(),
                "NACNST".to_owned(),
                "YACNST".to_owned()
            ][..]
        );
        assert_eq!(book.kind("GACNST"), Kind::ConYard);
        assert_eq!(book.kind("GAPILE"), Kind::Barracks);
        assert_eq!(book.role("HARV"), Role::Miner);
        assert_eq!(book.role("ENGINEER"), Role::Engineer);
        assert_eq!(book.role("AMCV"), Role::Mcv);
        assert_eq!(book.role("SPY"), Role::Spy);
        assert_eq!(Catalog::fallback().role("SPY"), Role::Spy);
        assert_eq!(Catalog::fallback().facts("SPY").lane, Lane::Infantry);
        assert!(Catalog::fallback().facts("SPY").is_spy);
        assert_eq!(book.kind("CAOILD"), Kind::Oil);
        assert_eq!(book.kind("GTGCAN"), Kind::Defense);
        assert!(book.catalog().facts("GTGCAN").is_powered_defense);
        assert_eq!(book.kind("NAMISL"), Kind::Superweapon);
        let f = book.catalog().facts("APOC");
        assert_eq!(f, Catalog::unknown_facts());
        assert_eq!(f.registered, "");
        assert_eq!(f.kind, Kind::Other);
        assert_eq!(f.role, Role::Unknown);
        assert_eq!(f.lane, Lane::Unknown);
        assert_eq!(f.produces, Lane::Unknown);
        assert!(!f.is_building);
        assert!(!f.is_defense);
        assert!(!f.is_aa);
        assert!(!f.is_mcv);
        assert!(!f.is_harvester);
        assert!(!f.is_engineer);
        assert!(!f.is_spy);
        assert!(!f.is_transport);
        assert!(!f.is_superweapon);
        assert!(!f.is_tech_site);
        assert!(!f.is_capturable);
        assert!(!f.is_powered_defense);
        assert!(!f.is_economy);
        assert_eq!(TypeFacts::default(), *Catalog::unknown_facts());

        let fallback = Catalog::fallback();
        assert!(!fallback.rules_loaded());
        assert!(!fallback.known("YARD"));
        assert!(!fallback.codes_for_kind(Kind::Power).is_empty());
        assert!(!fallback.codes_for_role(Role::Miner).is_empty());
        assert_eq!(fallback.kind("YARD"), Kind::Other);
        assert_eq!(fallback.facts("YARD").registered, "");
        assert!(fallback.known("GACNST"));
        assert_eq!(
            fallback.codes_for_kind(Kind::Power),
            &[
                "GAPOWR".to_owned(),
                "NANRCT".to_owned(),
                "NAPOWR".to_owned(),
                "YAPOWR".to_owned()
            ][..]
        );

        let b = compile(SYNTHETIC);
        assert!(b.catalog().rules_loaded());
        // A compiled catalog never inherits the no-rules fallback table.
        assert!(!b.catalog().known("GACNST"));
        let missing = b.catalog().facts("NOT_A_TYPE");
        assert_eq!(missing, Catalog::unknown_facts());
        assert_eq!(b.kind("NOT_A_TYPE"), Kind::Other);
        assert_eq!(b.role("NOT_A_TYPE"), Role::Unknown);
        assert!(!b.has_role("NOT_A_TYPE", Role::Miner));
        assert!(!b.catalog().known("NOT_A_TYPE"));
    }

    #[test]
    fn building_factory_marks_a_construction_yard() {
        let mut ini = Ini::new();
        merge(
            &mut ini,
            b"[General]\n[InfantryTypes]\n[VehicleTypes]\n[AircraftTypes]\n\
              [BuildingTypes]\n0=YARDY\n[YARDY]\nFactory=BuildingType\n",
        )
        .unwrap();
        let book = Book::compile(&ini, &Ini::new()).unwrap();
        assert_eq!(book.kind("YARDY"), Kind::ConYard);
        assert_eq!(book.catalog().facts("YARDY").produces, Lane::Building);
        assert_eq!(book.codes_of_kind(Kind::ConYard), &["YARDY".to_owned()][..]);
    }

    #[test]
    fn minimal_book_compiles_and_indexes_a_single_type() {
        let mut ini = Ini::new();
        merge(
            &mut ini,
            b"[General]\n[InfantryTypes]\n[VehicleTypes]\n[AircraftTypes]\n\
              [BuildingTypes]\n0=YARD\n[YARD]\nConstructionYard=yes\n",
        )
        .unwrap();
        let book = Book::compile(&ini, &Ini::new()).unwrap();
        assert!(book.catalog().rules_loaded());
        assert_eq!(book.kind("YARD"), Kind::ConYard);
        assert_eq!(book.role("YARD"), Role::Unknown);
        assert_eq!(book.codes_of_kind(Kind::ConYard), &["YARD".to_owned()][..]);
        assert_eq!(book.kind("MISSING"), Kind::Other);
        assert_eq!(book.role("MISSING"), Role::Unknown);
        assert!(book.codes_of_kind(Kind::Defense).is_empty());
    }

    #[test]
    fn construction_yard_flag_is_parsed_on_stats() {
        let b = compile(SYNTHETIC);
        assert!(b.get("YARD", "building", 0, None).construction_yard);
        assert!(!b.get("POWR", "building", 0, None).construction_yard);
        assert!(!b.get("TANK", "vehicle", 0, None).construction_yard);
        assert!(
            !Book::default()
                .get("YARD", "building", 0, None)
                .construction_yard
        );
    }

    #[test]
    fn owners_are_parsed_bounded_and_uppercased() {
        let b = compile(SYNTHETIC);
        assert_eq!(
            b.entries.get("TANK").unwrap().owners,
            vec!["AMERICANS".to_owned(), "BRITISH".to_owned()]
        );
        assert!(b.entries.get("YARD").unwrap().owners.is_empty());
        let names = (0..70)
            .map(|i| format!(" O{i} "))
            .collect::<Vec<_>>()
            .join(",");
        let b = compile(&format!("[APOC]\nOwner={names}"));
        let owners = &b.entries.get("APOC").unwrap().owners;
        assert_eq!(owners.len(), 64);
        assert_eq!(owners.first().map(String::as_str), Some("O0"));
        assert_eq!(owners.last().map(String::as_str), Some("O63"));
    }
}
