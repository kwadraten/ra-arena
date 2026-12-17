//! Ares's own no-rules fallback priors for public play.
//!
//! These rows reproduce the coarse fallback classification and minimal
//! no-rules catalog this crate has always used when no rule layer is loaded.
//! They are Ares's own public-play fallback, not a retail-derived rubric:
//! no row is merged into a catalog compiled from loaded rules, none overrides
//! an explicit `Stats` profile or grants an order, and unknown codes keep the
//! documented unknown defaults.
use super::*;

/// Fallback Stats treats the code as a building even without a matching
/// caller category; this mirrors the legacy building-name prior.
const BUILDING: u16 = 1 << 0;
/// `Power=` prior: a positive power plant instead of the building drain.
const POWER_PLANT: u16 = 1 << 1;
/// Powered defense prior, shared with the fallback catalog.
const POWERED: u16 = 1 << 2;
const REPAIR: u16 = 1 << 3;
/// Control and radiation immunity prior (miners, drone, deployed slave mine).
const IMMUNE_CONTROL_RAD: u16 = 1 << 4;
const DETECTOR: u16 = 1 << 5;
const DISGUISE: u16 = 1 << 6;
const DEMOLITION: u16 = 1 << 7;
/// Excluded from the fallback `Spyable` prior (`TECH` list).
const TECH: u16 = 1 << 8;
const AIR_TARGET: u16 = 1 << 9;
/// Air-body prior independent of the caller category (`JUMPJET`).
const FLYING: u16 = 1 << 10;
/// Deployed crew mine host prior when no rules are loaded.
const MINE_HOST: u16 = 1 << 11;

/// One typed prior row. `kind`/`role` drive `Catalog::fallback()` when `kind`
/// is `Some`; the remaining fields drive only the no-rules `Stats` fallback.
#[derive(Clone, Copy)]
pub(super) struct Prior {
    pub(super) code: &'static str,
    pub(super) kind: Option<Kind>,
    pub(super) role: Role,
    flags: u16,
    /// `(startup, income, frequency)` cash ticks.
    income: (i32, i32, i32),
    effect: Effect,
    /// Weapon damage-type/status mask applied to the fallback primary slot.
    mask: u8,
    control_slots: u8,
    /// `SuperWeaponTypes` timer key for a fallback superweapon building.
    timer: &'static str,
}

impl Prior {
    fn has(self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

const BASE: Prior = Prior {
    code: "",
    kind: None,
    role: Role::Unknown,
    flags: 0,
    income: (0, 0, 0),
    effect: Effect::Damage,
    mask: 0,
    control_slots: 0,
    timer: "",
};

/// Sorted by code for deterministic binary-search lookup.
const ROWS: &[Prior] = &[
    Prior {
        code: "ADOG",
        flags: DETECTOR,
        ..BASE
    },
    Prior {
        code: "AMCV",
        kind: Some(Kind::Other),
        role: Role::Mcv,
        ..BASE
    },
    Prior {
        code: "AMRADR",
        kind: Some(Kind::Radar),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "APOC",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "ATESLA",
        kind: Some(Kind::Defense),
        flags: POWERED,
        ..BASE
    },
    Prior {
        code: "CAAIRP",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CAHOSP",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CAMACH",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CAOILD",
        kind: Some(Kind::Oil),
        flags: BUILDING | TECH,
        income: (1000, 20, 100),
        ..BASE
    },
    Prior {
        code: "CAOUTP",
        flags: BUILDING | TECH | REPAIR,
        ..BASE
    },
    Prior {
        code: "CAPOWR",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CASLAB",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CATHOSP",
        flags: BUILDING | TECH,
        ..BASE
    },
    Prior {
        code: "CMIN",
        kind: Some(Kind::Other),
        role: Role::Miner,
        flags: IMMUNE_CONTROL_RAD,
        ..BASE
    },
    Prior {
        code: "DESO",
        mask: RAD,
        ..BASE
    },
    Prior {
        code: "DOG",
        flags: DETECTOR,
        ..BASE
    },
    Prior {
        code: "DRON",
        flags: IMMUNE_CONTROL_RAD,
        effect: Effect::Parasite,
        mask: DRONE,
        ..BASE
    },
    Prior {
        code: "ENGINEER",
        kind: Some(Kind::Other),
        role: Role::Engineer,
        ..BASE
    },
    Prior {
        code: "FLAKT",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "FV",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "GAAIRC",
        kind: Some(Kind::Radar),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GACNST",
        kind: Some(Kind::ConYard),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GACSPH",
        kind: Some(Kind::Superweapon),
        timer: "ChronoSphereSpecial",
        ..BASE
    },
    Prior {
        code: "GADEPT",
        flags: REPAIR,
        ..BASE
    },
    Prior {
        code: "GAPILE",
        kind: Some(Kind::Barracks),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GAPILL",
        kind: Some(Kind::Defense),
        ..BASE
    },
    Prior {
        code: "GAPOWR",
        kind: Some(Kind::Power),
        flags: BUILDING | POWER_PLANT,
        ..BASE
    },
    Prior {
        code: "GAREFN",
        kind: Some(Kind::Refinery),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GATECH",
        kind: Some(Kind::Lab),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GAWEAP",
        kind: Some(Kind::Factory),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "GAWEAT",
        kind: Some(Kind::Superweapon),
        timer: "LightningStormSpecial",
        ..BASE
    },
    Prior {
        code: "GGI",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "GHOST",
        flags: DEMOLITION,
        ..BASE
    },
    Prior {
        code: "GTGCAN",
        kind: Some(Kind::Defense),
        flags: POWERED,
        ..BASE
    },
    Prior {
        code: "HARV",
        kind: Some(Kind::Other),
        role: Role::Miner,
        flags: IMMUNE_CONTROL_RAD,
        ..BASE
    },
    Prior {
        code: "HTK",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "JUMPJET",
        flags: FLYING,
        ..BASE
    },
    Prior {
        code: "MGTK",
        flags: DISGUISE,
        ..BASE
    },
    Prior {
        code: "MIND",
        effect: Effect::Control,
        mask: CONTROL,
        control_slots: 3,
        ..BASE
    },
    Prior {
        code: "NACNST",
        kind: Some(Kind::ConYard),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "NADEPT",
        flags: REPAIR,
        ..BASE
    },
    Prior {
        code: "NAHAND",
        kind: Some(Kind::Barracks),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "NAIRON",
        kind: Some(Kind::Superweapon),
        timer: "IronCurtainSpecial",
        ..BASE
    },
    Prior {
        code: "NALASR",
        kind: Some(Kind::Defense),
        ..BASE
    },
    Prior {
        code: "NAMISL",
        kind: Some(Kind::Superweapon),
        timer: "NukeSpecial",
        ..BASE
    },
    Prior {
        code: "NANRCT",
        kind: Some(Kind::Power),
        flags: BUILDING | POWER_PLANT,
        ..BASE
    },
    Prior {
        code: "NAPOWR",
        kind: Some(Kind::Power),
        flags: BUILDING | POWER_PLANT,
        ..BASE
    },
    Prior {
        code: "NAPSIS",
        kind: Some(Kind::Radar),
        flags: BUILDING | DETECTOR,
        ..BASE
    },
    Prior {
        code: "NARADR",
        kind: Some(Kind::Radar),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "NAREFN",
        kind: Some(Kind::Refinery),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "NATECH",
        kind: Some(Kind::Lab),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "NAWEAP",
        kind: Some(Kind::Factory),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "PCV",
        kind: Some(Kind::Other),
        role: Role::Mcv,
        ..BASE
    },
    Prior {
        code: "SENGINEER",
        kind: Some(Kind::Other),
        role: Role::Engineer,
        ..BASE
    },
    Prior {
        code: "SMCV",
        kind: Some(Kind::Other),
        role: Role::Mcv,
        ..BASE
    },
    Prior {
        code: "SMIN",
        kind: Some(Kind::Other),
        role: Role::Miner,
        flags: IMMUNE_CONTROL_RAD,
        ..BASE
    },
    Prior {
        code: "SPY",
        kind: Some(Kind::Other),
        role: Role::Spy,
        ..BASE
    },
    Prior {
        code: "TANY",
        flags: DEMOLITION,
        ..BASE
    },
    Prior {
        code: "TESLA",
        kind: Some(Kind::Defense),
        flags: POWERED,
        ..BASE
    },
    Prior {
        code: "YABRCK",
        kind: Some(Kind::Barracks),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "YACNST",
        kind: Some(Kind::ConYard),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "YAGGUN",
        kind: Some(Kind::Defense),
        ..BASE
    },
    Prior {
        code: "YAGNTC",
        kind: Some(Kind::Superweapon),
        timer: "GeneticConverterSpecial",
        ..BASE
    },
    Prior {
        code: "YAPOWR",
        kind: Some(Kind::Power),
        flags: BUILDING | POWER_PLANT,
        ..BASE
    },
    Prior {
        code: "YAPPET",
        kind: Some(Kind::Superweapon),
        timer: "PsychicDominatorSpecial",
        ..BASE
    },
    Prior {
        code: "YAPSYT",
        kind: Some(Kind::Defense),
        flags: POWERED,
        ..BASE
    },
    Prior {
        code: "YAREFN",
        kind: Some(Kind::Refinery),
        flags: BUILDING | IMMUNE_CONTROL_RAD | MINE_HOST,
        ..BASE
    },
    Prior {
        code: "YATECH",
        kind: Some(Kind::Lab),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "YAWEAP",
        kind: Some(Kind::Factory),
        flags: BUILDING,
        ..BASE
    },
    Prior {
        code: "YENGINEER",
        kind: Some(Kind::Other),
        role: Role::Engineer,
        ..BASE
    },
    Prior {
        code: "YTNK",
        flags: AIR_TARGET,
        ..BASE
    },
    Prior {
        code: "YURI",
        flags: DETECTOR,
        effect: Effect::Control,
        mask: CONTROL,
        ..BASE
    },
    Prior {
        code: "YURIPR",
        effect: Effect::Control,
        mask: CONTROL,
        ..BASE
    },
];

fn lookup(code: &str) -> Option<&'static Prior> {
    ROWS.binary_search_by_key(&code, |p| p.code)
        .ok()
        .map(|i| &ROWS[i])
}

/// Catalog entries for the minimal no-rules fallback, as `(code, kind, role,
/// powered_defense)`.
pub(super) fn catalog_rows() -> impl Iterator<Item = (&'static str, Kind, Role, bool)> {
    ROWS.iter().filter_map(|p| {
        let kind = p.kind?;
        Some((p.code, kind, p.role, p.has(POWERED)))
    })
}

/// Coarse no-rules `Stats` prior. A loaded rules entry never reaches this.
pub(super) fn stats(code: &str, category: &str) -> Stats {
    let row = lookup(code).copied().unwrap_or(BASE);
    let building = category == "building" || row.has(BUILDING);
    let infantry = category == "infantry";
    let mut s = base_stats(
        &Section::new(),
        building,
        category == "aircraft" || row.has(FLYING),
    );
    s.mode.infantry = infantry;
    (s.price, s.full, s.armor, s.speed) = if building {
        (1000, 900, 7, 0)
    } else if infantry {
        (200, 110, 0, 10)
    } else {
        (800, 350, 6, 14)
    };
    if row.has(IMMUNE_CONTROL_RAD) {
        s.immune |= CONTROL | RAD;
    }
    s.repair = row.has(REPAIR);
    s.capturable = building;
    (s.startup, s.income, s.frequency) = row.income;
    s.engineer = row.role == Role::Engineer;
    s.spy = row.role == Role::Spy;
    s.detector = row.has(DETECTOR);
    s.disguised_still = row.has(DISGUISE);
    s.spyable = building && !row.has(TECH);
    s.demolition = row.has(DEMOLITION);
    s.power = if row.has(POWER_PLANT) {
        150
    } else if building {
        -30
    } else {
        0
    };
    s.powered = row.has(POWERED);
    if building && !s.powered && !matches!(row.kind, Some(Kind::Defense)) {
        return s;
    }
    s.primary = Slot {
        base: if infantry { 18 } else { 58 },
        burst: 1,
        range: 5 * SCALE,
        reload: 50,
        ground: true,
        air: row.has(AIR_TARGET),
        flags: row.mask,
        effect: row.effect,
        verses: [1000; 11],
        ..Slot::default()
    };
    if row.effect == Effect::Control {
        s.control_slots = if row.control_slots > 0 {
            row.control_slots
        } else {
            1
        };
    }
    s
}

/// Legacy no-rules short-game base unit prior.
pub(super) fn base_unit(code: &str) -> bool {
    lookup(code).is_some_and(|p| p.role == Role::Mcv)
}

/// Legacy no-rules yard mapping, kept in step with `strategic::REBUILD`.
pub(super) fn yard_for(code: &str) -> Option<&'static str> {
    crate::strategic::REBUILD
        .iter()
        .find_map(|&(yard, _, _, mcv)| (mcv == code).then_some(yard))
}

/// Legacy no-rules buildable-ground prior: clear and road only.
pub(super) fn buildable_land(k: u8) -> bool {
    k < 2
}

/// Legacy no-rules crate overlay prior.
pub(super) fn water_crate(overlay: &str) -> Option<bool> {
    [("CRATE", false), ("WCRATE", true)]
        .into_iter()
        .find_map(|(code, water)| (code == overlay).then_some(water))
}

/// Legacy no-rules superweapon timer mapping.
pub(super) fn supports(code: &str, timer: &str) -> bool {
    lookup(code).is_some_and(|p| !p.timer.is_empty() && p.timer == timer)
}

/// Legacy no-rules deployed crew mine host prior.
pub(super) fn mine_host(code: &str) -> bool {
    lookup(code).is_some_and(|p| p.has(MINE_HOST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests::compile;

    #[test]
    fn prior_rows_are_sorted_and_unique() {
        for pair in ROWS.windows(2) {
            assert!(pair[0].code < pair[1].code, "{:?}", pair[0].code);
        }
    }

    #[test]
    fn fallback_stats_keep_their_documented_priors() {
        // Building category and economy-building prior codes.
        let base = stats("NAREFN", "");
        assert!(base.building);
        assert_eq!(
            (base.price, base.full, base.armor, base.speed, base.power),
            (1000, 900, 7, 0, -30)
        );
        assert!(base.capturable && base.spyable && base.primary.base == 0);
        // Known defenses keep a primary slot; powered ones are marked.
        let turret = stats("GTGCAN", "");
        assert!(!turret.building && turret.powered);
        assert_eq!(
            (turret.price, turret.full, turret.armor, turret.speed),
            (800, 350, 6, 14)
        );
        assert!(turret.primary.base > 0);
        let pillbox = stats("GAPILL", "building");
        assert!(pillbox.building && !pillbox.powered && pillbox.primary.base == 58);
        // Power plants, oil income and tech exemptions.
        let plant = stats("GAPOWR", "");
        assert_eq!(plant.power, 150);
        let oil = stats("CAOILD", "");
        assert_eq!((oil.startup, oil.income, oil.frequency), (1000, 20, 100));
        assert!(!oil.spyable);
        assert!(!stats("CAHOSP", "").spyable);
        // Units: miners are immune and engineers/spies carry their flags.
        let miner = stats("HARV", "vehicle");
        assert!(miner.immune_to_control());
        assert_eq!(miner.primary.base, 58);
        assert!(stats("ENGINEER", "").engineer && stats("SPY", "").spy);
        assert!(stats("ADOG", "").detector && stats("NAPSIS", "").detector);
        assert!(stats("MGTK", "").disguised_still);
        assert!(stats("GHOST", "").demolition);
        assert!(stats("DRON", "").primary.effect == Effect::Parasite);
        assert_eq!(stats("MIND", "").control_slots, 3);
        assert_eq!(stats("YURI", "").control_slots, 1);
        assert!(stats("JUMPJET", "").air);
        assert!(!stats("APOC", "").air && stats("APOC", "").primary.air);
        // Infantry defaults and unknown codes.
        let rifle = stats("UNKNOWN", "infantry");
        assert_eq!(
            (
                rifle.price,
                rifle.full,
                rifle.armor,
                rifle.speed,
                rifle.primary.base
            ),
            (200, 110, 0, 10, 18)
        );
        let unknown = stats("NOT_A_TYPE", "vehicle");
        assert_eq!(
            (unknown.price, unknown.full, unknown.armor, unknown.speed),
            (800, 350, 6, 14)
        );
    }

    #[test]
    fn book_fallback_queries_agree_with_fallback_catalog() {
        let book = Book::default();
        let catalog = Catalog::fallback();
        for &(yard, _, _, mcv) in crate::strategic::REBUILD {
            assert_eq!(book.yard_for(mcv), Some(yard), "{mcv}");
            assert_eq!(book.kind(yard), Kind::ConYard, "{yard}");
            assert!(book.base_unit(mcv), "{mcv}");
            assert!(book.has_role(mcv, Role::Mcv), "{mcv}");
        }
        assert!(!book.base_unit("HARV"));
        for code in catalog.codes_for_kind(Kind::Superweapon) {
            assert!(book.supports(
                code,
                match code.as_str() {
                    "NAMISL" => "NukeSpecial",
                    "NAIRON" => "IronCurtainSpecial",
                    "GAWEAT" => "LightningStormSpecial",
                    "GACSPH" => "ChronoSphereSpecial",
                    "YAPPET" => "PsychicDominatorSpecial",
                    "YAGNTC" => "GeneticConverterSpecial",
                    other => panic!("unexpected fallback superweapon {other}"),
                }
            ));
            assert!(!book.supports(code, "WrongSpecial"));
        }
        assert!(!book.supports("GAREFN", "NukeSpecial"));
        assert_eq!(book.water_crate("CRATE"), Some(false));
        assert_eq!(book.water_crate("WCRATE"), Some(true));
        assert_eq!(book.water_crate("OTHER"), None);
        assert!(book.buildable_land(0) && book.buildable_land(1) && !book.buildable_land(2));
        assert!(book.mine_host("YAREFN"));
        assert!(!book.mine_host("HARV"));
        // A compiled rules book does not use these fallbacks.
        let rules_book = compile("");
        assert!(!rules_book.base_unit("AMCV"));
        assert_eq!(rules_book.yard_for("AMCV"), None);
        assert!(!rules_book.supports("NAMISL", "NukeSpecial"));
        assert_eq!(rules_book.water_crate("CRATE"), None);
    }
}
