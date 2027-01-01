//! Independent stock-rule adapter. Only the subset used by planners is compiled.
//! Never infer a build right or target permission from a rule entry.
use crate::world::*;
use buro_search::{Blast, Hit, SCALE};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::{Path, PathBuf},
};
type Section = BTreeMap<String, String>;
type Ini = BTreeMap<String, Section>;
mod build_time;
mod catalog;
pub(crate) use build_time::period_for;
mod clearance;
mod utility;
pub use catalog::Lane;
pub use catalog::{Catalog, Kind, Role, TypeFacts};
pub use utility::{Channel, Service};
mod crew;
mod fallback;
mod flight;
mod modes;
mod prerequisites;
mod technology;
pub(crate) use technology::{Industry, PublicTech};
mod unlocks;
pub(crate) use unlocks::Unlocks;
mod radiation;
mod spawn;
pub use spawn::{Sortie, Spawn};
const ARMORS: [&str; 11] = [
    "none",
    "flak",
    "plate",
    "light",
    "medium",
    "heavy",
    "wood",
    "steel",
    "concrete",
    "special_1",
    "special_2",
];
const CAP: usize = 8 * 1024 * 1024;

// Stock-rule fallbacks used only when the corresponding `[General]` or
// `[CombatDamage]` key is absent from the loaded layers. A present key always
// wins. These are Buro's dependency-free defaults for partial synthetic rule
// fixtures, not an independent retail rule table.
/// `NormalTargetingDelay` when absent.
const FALLBACK_NORMAL_TARGETING_DELAY: i32 = 27;
/// `RepairRate` per frame when absent; converted to a period below.
const FALLBACK_REPAIR_RATE: f64 = 0.016;
/// `BuildSpeed` at the 1000 scale when absent.
const FALLBACK_BUILD_SPEED: i32 = 700;
/// `RefundPercent` at the 1000 scale when absent.
const FALLBACK_REFUND_PERCENT: i32 = 500;
/// `RepairPercent` at the 1000 scale when absent.
const FALLBACK_REPAIR_PERCENT: i32 = 150;
/// `ConditionRed` at the 100 scale when absent.
const FALLBACK_CONDITION_RED: i32 = 25;
/// `HarvesterLoadRate` when absent, before the per-tick gather conversion.
const FALLBACK_HARVESTER_LOAD_RATE: i32 = 2;
/// `BuildupTime` at the 900 scale when absent.
const FALLBACK_BUILDUP_TIME: i32 = 54;
/// `[Riparius] Value` when the section or key is absent.
const FALLBACK_ORE_VALUE: i32 = 25;
/// `[Cruentus] Value` when the section or key is absent.
const FALLBACK_GEM_VALUE: i32 = 50;
/// `OccupyWeaponRange` when absent.
const FALLBACK_OCCUPY_WEAPON_RANGE: i32 = 5 * SCALE;

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let mut data = vec![];
    std::fs::File::open(path)?
        .take(CAP as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > CAP {
        return Err(bad("rules file too large"));
    }
    Ok(data)
}
fn merge(ini: &mut Ini, data: &[u8]) -> io::Result<()> {
    if data.len() > CAP || data.contains(&0) {
        return Err(bad("expected single-byte or UTF-8 INI"));
    }
    let text = String::from_utf8_lossy(data);
    let mut section = None;
    let mut keys = 0;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.split(';').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            let name = line
                .split_once(']')
                .ok_or_else(|| bad("unclosed INI section"))?
                .0[1..]
                .trim();
            if name.len() > 180 || name.is_empty() {
                return Err(bad("invalid INI section"));
            }
            if name.eq_ignore_ascii_case("#include") {
                return Err(bad("flatten INI includes before use"));
            }
            section = Some(ini.entry(name.to_owned()).or_default());
        } else if let (Some(s), Some((k, v))) = (section.as_deref_mut(), line.split_once('=')) {
            keys += 1;
            if keys > 131072 || k.len() > 256 || v.len() > 65536 {
                return Err(bad("INI key limit"));
            }
            s.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    if ini.len() > 16384 {
        return Err(bad("INI section limit"));
    }
    Ok(())
}
fn field<'a>(s: &'a Section, k: &str) -> &'a str {
    s.get(k).map_or("", String::as_str)
}
fn yes(s: &Section, k: &str, default: bool) -> bool {
    match field(s, k).to_ascii_lowercase().as_str() {
        "yes" | "1" | "true" => true,
        "no" | "0" | "false" => false,
        _ => default,
    }
}
fn real(v: &str) -> Option<f64> {
    let num = v
        .trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())?;
    Some(if v.trim().ends_with('%') {
        num / 100.
    } else {
        num
    })
}
fn value(s: &Section, k: &str, default: i32) -> i32 {
    field(s, k)
        .parse::<i32>()
        .unwrap_or(default)
        .clamp(-100000, 100000)
}
fn fixed(s: &Section, k: &str, scale: i32, default: i32) -> i32 {
    real(field(s, k))
        .map(|v| (v * f64::from(scale)).round() as i32)
        .unwrap_or(default)
}
fn has(s: &Section, k: &str, tag: &str) -> bool {
    field(s, k)
        .split(',')
        .any(|v| v.trim().eq_ignore_ascii_case(tag))
}
fn scaled(x: i32, factor: i32) -> i32 {
    ((x as i64 * factor as i64) / 1000).clamp(0, 100000) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Effect {
    #[default]
    Damage,
    Control,
    Parasite,
    Repair,
    Other,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    None,
    Frenzy,
    Lift,
    Erase,
    Charge,
    Strike,
    Drain,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Slot {
    pub status: Status,
    pub infinite: bool,
    pub grapple: bool,
    pub electric_assault: bool,
    pub bomb_disarm: bool,
    pub makes_disguise: bool,
    pub limbo_launch: bool,
    pub spawner: bool,
    pub shot_speed: i32,
    flight_model: flight::Flight,
    pub inviso: bool,
    pub arcing: bool,
    pub inaccurate: bool,
    pub rad_level: i32,
    pub sonic: bool,
    pub base: i32,
    pub burst: i32,
    pub range: i32,
    pub min: i32,
    pub reload: i32,
    pub radius: i32,
    pub edge: i32,
    pub air: bool,
    pub ground: bool,
    pub while_moving: bool,
    pub suicide: bool,
    pub effect: Effect,
    unused: bool,
    spares_allies: bool,
    no_transport: bool,
    flags: u8,
    verses: [i32; 11],
}
const RAD: u8 = 1;
const PSY: u8 = 2;
const POISON: u8 = 4;
const CONTROL: u8 = 8;
const DRONE: u8 = 16;
impl Slot {
    /// A bounded conventional payload can be estimated as direct damage.
    pub fn conventional_damage(&self) -> bool {
        !self.suicide
            && self.rad_level == 0
            && self.flags == 0
            && self.effect == Effect::Damage
            && self.status == Status::None
    }

    fn parse(ini: &Ini, name: &str) -> Self {
        let Some(s) = ini.get(name) else {
            return Self::default();
        };
        let empty = Section::new();
        let wh = ini.get(field(s, "Warhead")).unwrap_or(&empty);
        let id = field(s, "Projectile");
        let p = ini
            .get(id)
            .or_else(|| {
                if id.is_empty() {
                    return None;
                }
                let mut matches = ini.iter().filter(|(k, _)| k.eq_ignore_ascii_case(id));
                let (_, p) = matches.next()?;
                matches.next().is_none().then_some(p)
            })
            .unwrap_or(&empty);
        let mut verses = [1000; 11];
        for (factor, v) in verses.iter_mut().zip(
            field(wh, "Verses")
                .split(',')
                .filter(|_| wh.contains_key("Verses")),
        ) {
            *factor = real(v)
                .map(|x| (1000. * x).round() as i32)
                .unwrap_or(0)
                .clamp(0, 10000);
        }
        let mut base = value(s, "Damage", 0);
        if yes(s, "IsSonic", false) {
            // The beam deals its ambient damage in every frame that it lies on
            // the target: about four frames at full range and nine up close.
            base = base.max(value(s, "AmbientDamage", 0) * 5);
        }
        let flag = |k| yes(s, k, false) || yes(wh, k, false);
        let status = if flag("Psychedelic") {
            Status::Frenzy
        } else if flag("IsLocomotor") {
            Status::Lift
        } else if flag("Temporal") {
            Status::Erase
        } else if flag("IvanBomb") {
            Status::Charge
        } else if flag("Airstrike") {
            Status::Strike
        } else if flag("DrainWeapon") {
            Status::Drain
        } else {
            Status::None
        };
        let effect = if yes(wh, "MindControl", false) {
            Effect::Control
        } else if yes(wh, "Parasite", false) {
            Effect::Parasite
        } else if base < 0 {
            Effect::Repair
        } else if status != Status::None
            || [
                "Temporal",
                "IvanBomb",
                "IsLocomotor",
                "Spawner",
                "DrainWeapon",
                "ElectricAssault",
                "MakesDisguise",
                "BombDisarm",
                "LimboLaunch",
                "Airstrike",
            ]
            .iter()
            .any(|k| yes(s, k, false) || yes(wh, k, false))
        {
            Effect::Other
        } else {
            Effect::Damage
        };
        let mut flags = 0;
        for (k, mask) in [
            ("Radiation", RAD),
            ("PsychicDamage", PSY),
            ("Poison", POISON),
        ] {
            if yes(wh, k, false) {
                flags |= mask;
            }
        }
        if effect == Effect::Control {
            flags |= CONTROL;
        }
        if effect == Effect::Parasite {
            flags |= DRONE;
        }
        let range = fixed(s, "Range", SCALE, 0).clamp(0, 128 * SCALE);
        Self {
            status,
            unused: yes(s, "NeverUse", false),
            no_transport: !yes(s, "FireInTransport", true),
            infinite: yes(s, "InfiniteMindControl", false),
            grapple: yes(wh, "Parasite", false) && value(wh, "Paralyzes", 0) > 0,
            electric_assault: flag("ElectricAssault"),
            bomb_disarm: flag("BombDisarm"),
            makes_disguise: flag("MakesDisguise"),
            limbo_launch: flag("LimboLaunch"),
            spawner: yes(s, "Spawner", false),
            shot_speed: (value(s, "Speed", 0).clamp(0, 100) * SCALE / 100).min(255),
            flight_model: flight::Flight::parse(ini, s, p),
            rad_level: value(s, "RadLevel", 0).clamp(0, 100000),
            inviso: yes(p, "Inviso", false) && value(p, "ROT", 0) == 0 && value(s, "Arm", 0) == 0,
            arcing: yes(p, "Arcing", false) && value(p, "ROT", 0) == 0 && value(s, "Arm", 0) == 0,
            inaccurate: yes(p, "Inaccurate", false),
            base,
            range,
            sonic: yes(s, "Sonic", false) || yes(wh, "Sonic", false),
            min: fixed(s, "MinimumRange", SCALE, 0).clamp(0, range),
            reload: value(s, "ROF", 0).clamp(0, 10000),
            burst: value(s, "Burst", 1).clamp(1, 64),
            radius: fixed(wh, "CellSpread", SCALE, 0).clamp(0, 32 * SCALE),
            edge: fixed(wh, "PercentAtMax", 100, 100).clamp(0, 100),
            air: yes(p, "AA", false),
            ground: yes(p, "AG", true),
            while_moving: yes(s, "FireWhileMoving", true)
                && !yes(s, "UseSparkParticles", false)
                && !yes(s, "UseFireParticles", false)
                && !yes(wh, "Temporal", false),
            suicide: yes(s, "Suicide", false),
            spares_allies: !yes(wh, "AffectsAllies", true),
            verses,
            flags,
            effect,
        }
    }
    /// Whether it hurts anything at all. The camera of a spy plane does not.
    pub fn harms(self) -> bool {
        self.base > 0 && self.verses.iter().any(|&v| v > 0)
    }
    pub fn damage(self, d: &Stats) -> i32 {
        if self.flags & d.immune != 0 {
            return 0;
        }
        scaled(self.base, self.verses.get(d.armor).copied().unwrap_or(0))
    }
    fn hit(self, a: &Stats, d: &Stats) -> Hit {
        if self.effect != Effect::Damage
            || self.range <= 0
            || self.reload == 0
            || if d.air { !self.air } else { !self.ground }
        {
            return Hit::default();
        }
        let damage = scaled(self.damage(d), a.firepower);
        if damage <= 0 {
            return Hit::default();
        }
        Hit {
            damage,
            burst: self.burst as u8,
            locked: a.mobile(self, true),
            no_auto: !a.passive,
            range: self.range,
            min: self.min,
            reload: a.reload(&self),
            moving: a.mobile(self, false),
            suicide: self.suicide,
            splash: self.radius,
            edge: self.edge,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stats {
    mode: modes::Selection,
    pub control_slots: u8,
    pub control_limit: i32,
    pub body_known: bool,
    pub docks: i32,
    pub ammo: i32,
    /// Minimum pad service interval in simulation frames for a single-shot sortie.
    pub pad_cycle: i32,
    pub deployer: bool,
    pub deploy_fire: bool,
    pub deployed: Slot,
    pub income: i32,
    pub startup: i32,
    pub frequency: i32,
    pub factory: &'static str,
    pub vehicle_bay: bool,
    pub units_cost: i32,
    pub detector: bool,
    pub detect_range: i32,
    pub disguised_still: bool,
    pub engineer: bool,
    pub spy: bool,
    pub spyable: bool,
    pub demolition: bool,
    pub naval: bool,
    pub organic: bool,
    pub amphibious: bool,
    pub aircraft: bool,
    pub occupier: bool,
    pub can_occupy: bool,
    pub occupy_fire: bool,
    pub capacity: i32,
    pub occupy: Slot,
    pub bunker: bool,
    pub bunker_fit: bool,
    pub turret: bool,
    /// Animated chassis turn rate, in 1/256 revolution per frame. A zero
    /// estimate means unknown or instantaneous. It is not projectile ROT.
    pub rot: i32,
    /// Vehicle-type overrides before shots 2..5. A negative one leaves
    /// the engine's 3..5-frame interval unknown to the controller.
    pub burst_delays: [i32; 4],
    pub suppression: i32,
    pub refund_base: i32,
    pub crewed: bool,
    pub multiplier: i32,
    pub storage: i32,
    pub unsellable: bool,
    pub free_unit: bool,
    pub train_time: Option<i32>,
    pub grinder: bool,
    pub crush: bool,
    pub omni_crush: bool,
    pub omni_crush_resistant: bool,
    pub crushable: bool,
    pub deployed_crushable: bool,
    pub price: i32,
    pub full: i32,
    pub speed: i32,
    /// Nominal horizontal jumpjet cruise in leptons per frame. Zero
    /// leaves this kind of flight unspecified. Ground speed is separate.
    jumpjet_speed: i32,
    pub sight: i32,
    pub power: i32,
    pub powered: bool,
    pub air: bool,
    pub missile_spawn: bool,
    pub mobile_fire: bool,
    pub opportunity: bool,
    pub passive: bool,
    pub trainable: bool,
    pub size: i32,
    pub seats: i32,
    pub size_limit: i32,
    pub ifv_mode: i32,
    pub gunner: bool,
    pub sensors_sight: i32,
    pub airstrike_team: i32,
    pub airstrike_recharge: i32,
    pub adjacent: i32,
    pub base_normal: bool,
    pub footprint: (i32, i32),
    pub building: bool,
    pub construction_yard: bool,
    pub explodes: bool,
    pub repair: bool,
    pub click_repair: bool,
    pub capturable: bool,
    pub gate: bool,
    pub critical: bool,
    dont_score: bool,
    unit_like_building: bool,
    pub cost_known: bool,
    pub primary: Slot,
    pub secondary: Slot,
    pub death: Slot,
    pub veteran: u8,
    pub(crate) armor: usize,
    immune: u8,
    firepower: i32,
    rof: i32,
}
impl Stats {
    /// Gate both purchases and vehicle orders on the rule's service
    /// capability. A naval yard repairs ships and a grinder is only an MCV
    /// prerequisite. Neither is a workshop for a tank.
    pub(crate) fn services(&self, naval: bool) -> bool {
        self.repair && self.naval == naval
    }
    /// For an air column and its exposure to fire use the same rate.
    /// A flight override cannot grant motion to an immobile object.
    pub fn cruise(&self) -> Option<i32> {
        (self.air && self.speed > 0 && self.jumpjet_speed > 0)
            .then_some(self.speed.min(self.jumpjet_speed))
    }

    /// Available slots for a layer, before the target's armour, status and
    /// weapon selection are known. Control and parasite weapons still have
    /// a contact distance but cannot count as direct gunfire.
    pub fn weapons(&self, air: bool) -> impl Iterator<Item = &Slot> {
        [&self.primary, &self.secondary]
            .into_iter()
            .filter(move |w| !w.unused && w.range > 0 && if air { w.air } else { w.ground })
    }
    pub fn guns(&self, air: bool) -> impl Iterator<Item = &Slot> {
        self.weapons(air)
            .filter(|w| w.effect == Effect::Damage && w.reload > 0 && !w.spawner && w.harms())
    }
    pub fn armed_on_ground(&self) -> bool {
        self.weapons(false).any(|w| w.base > 0)
    }
    pub fn reload(&self, slot: &Slot) -> i32 {
        scaled(slot.reload, self.rof).clamp(1, 10000)
    }
    /// Stock short-game count eligibility, not proof of a house's elimination.
    pub fn counts_as_building(&self) -> bool {
        self.building && self.critical && !self.dont_score && !self.unit_like_building
    }
    /// A necessary static gate. Existing targets and passive scans differ.
    /// A new travel order is not evidence of a retained lock, facing or locomotion.
    pub fn mobile(&self, slot: Slot, locked: bool) -> bool {
        self.mobile_fire && slot.while_moving && (locked || self.opportunity && self.passive)
    }
    /// Whether this unit can crush the target in the given deployment state.
    /// Ordinary crushers need a crushable target without deployed protection;
    /// OmniCrusher units also crush non-buildings without OmniCrushResistant.
    pub fn crushes(&self, target: &Stats, deployed: bool) -> bool {
        if target.building || target.air || self.air {
            return false;
        }
        let ordinary = self.crush && target.crushable && !(deployed && !target.deployed_crushable);
        let omni = self.omni_crush && !target.omni_crush_resistant;
        ordinary || omni
    }
    /// Conservative check when the target's deployment state is unobserved.
    pub fn definitely_crushes(&self, target: &Stats) -> bool {
        if target.building || target.air || self.air {
            return false;
        }
        let ordinary = self.crush && target.crushable && target.deployed_crushable;
        let omni = self.omni_crush && !target.omni_crush_resistant;
        ordinary || omni
    }
    /// Combat transports with independent passenger fire and the ability
    /// to run over armour retain their place in the combat line.
    pub(crate) fn fortress(&self) -> bool {
        self.omni_crush
            && self.open_topped()
            && self.seats > 0
            && !self.air
            && !self.naval
            && !self.building
    }
    pub fn crusher(&self) -> bool {
        self.crush || self.omni_crush
    }
    pub fn airstrike(&self) -> bool {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .any(|s| !s.unused && s.status == Status::Strike)
    }
    pub fn electric_assault(&self) -> bool {
        self.charge_range().is_some()
    }
    pub(crate) fn charge_range(&self) -> Option<i32> {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .find(|s| !s.unused && s.electric_assault)
            .map(|s| s.range)
    }
    pub fn drain(&self) -> bool {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .any(|s| !s.unused && s.status == Status::Drain)
    }
    pub fn bomb_disarm(&self) -> bool {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .any(|s| !s.unused && s.bomb_disarm)
    }
    pub fn makes_disguise(&self) -> bool {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .any(|s| !s.unused && s.makes_disguise)
    }
    pub fn limbo_launch(&self) -> bool {
        [self.primary, self.secondary, self.deployed]
            .into_iter()
            .any(|s| !s.unused && s.limbo_launch)
    }
    pub fn hit(&self, d: &Stats) -> Hit {
        self.selected(d)
            .map_or_else(Hit::default, |s| s.hit(self, d))
    }
    pub fn blast(&self, d: &Stats) -> Blast {
        if !self.explodes || self.death.radius == 0 {
            return Blast::default();
        }
        Blast {
            radius: self.death.radius,
            damage: self.death.damage(d),
            edge: self.death.edge,
        }
    }
    /// Only a friendly-safe instantaneous psychic blast can be evaluated
    /// as a one-shot alternative to the controller's usual attack.
    pub(crate) fn psychic_pulse(&self) -> Option<Slot> {
        let p = self.deployed;
        (self.deployer
            && self.deploy_fire
            && self.control_slots > 0
            && self.primary.effect == Effect::Control
            && p.flags == PSY
            && p.spares_allies
            && p.status == Status::None
            && p.effect == Effect::Damage
            && p.rad_level == 0
            && !p.suicide
            && p.ground
            && p.base > 0
            && p.reload > 0
            && p.radius >= SCALE)
            .then_some(p)
    }

    pub fn can_control(&self, d: &Stats) -> bool {
        self.control_slots > 0
            && !d.immune_to_control()
            && self.selected(d).is_some_and(|s| {
                s.effect == Effect::Control && s.verses.get(d.armor).is_some_and(|v| *v > 0)
            })
    }
    pub fn can_parasite(&self, d: &Stats) -> bool {
        !d.building
            && !d.immune_to_parasite()
            && self.selected(d).is_some_and(|s| {
                s.effect == Effect::Parasite
                    && (!s.grapple || (d.naval && !d.organic))
                    && s.damage(d) > 0
            })
    }
    pub fn open_topped(&self) -> bool {
        self.mode.open
    }
    pub fn may_board(&self, p: &Stats) -> bool {
        self.seats > 0
            && p.size > 0
            && self.size_limit >= p.size
            && self.seats >= p.size
            && !p.air
            && !p.building
    }
    pub fn hp(&self, o: Object) -> i32 {
        (self.full * o.hp.unwrap_or(100).max(1) / 100).max(1)
    }
    pub fn lanchester_profile(&self, id: u16) -> buro_strategy::lanchester::UnitProfile {
        use buro_strategy::lanchester::{ARMOR_COUNT, UnitProfile};
        let mut vs_ground_dps = [0_i32; ARMOR_COUNT];
        let mut vs_air_dps = [0_i32; ARMOR_COUNT];
        let mut can_hit_ground = false;
        let mut can_hit_air = false;
        let mut max_range = 0_i32;
        let mut max_splash = 0_i32;
        let mut dummy = *self;
        dummy.building = false;
        dummy.immune = 0;
        for armor in 0..ARMOR_COUNT {
            dummy.armor = armor;
            dummy.air = false;
            let hg = self.hit(&dummy);
            if hg.damage > 0 && hg.reload > 0 {
                can_hit_ground = true;
                max_range = max_range.max(hg.range / SCALE);
                max_splash = max_splash.max(hg.splash);
                let shots = i64::from(hg.burst.max(1));
                let cycle = i64::from(hg.reload.max(1)) + (shots - 1) * 4;
                vs_ground_dps[armor] =
                    (i64::from(hg.damage) * shots * 1000 / cycle).clamp(0, 100_000) as i32;
            }
            dummy.air = true;
            let ha = self.hit(&dummy);
            if ha.damage > 0 && ha.reload > 0 {
                can_hit_air = true;
                max_range = max_range.max(ha.range / SCALE);
                let shots = i64::from(ha.burst.max(1));
                let cycle = i64::from(ha.reload.max(1)) + (shots - 1) * 4;
                vs_air_dps[armor] =
                    (i64::from(ha.damage) * shots * 1000 / cycle).clamp(0, 100_000) as i32;
            }
        }
        UnitProfile {
            id,
            cost: self.price.max(1),
            hp: self.full.max(1),
            armor: self.armor.min(ARMOR_COUNT - 1),
            range_cells: max_range.max((self.primary.range / SCALE).clamp(1, 24)),
            speed: self.speed.max(1),
            air: self.air,
            naval: self.naval,
            building: self.building,
            can_hit_ground,
            can_hit_air,
            vs_ground_dps,
            vs_air_dps,
            control_slots: i32::from(self.control_slots),
            immune_psionics: self.immune_to_control(),
            parasite: self.primary.effect == Effect::Parasite
                || self.secondary.effect == Effect::Parasite,
            crusher: self.crush,
            omni_crusher: self.omni_crush,
            crushable: self.crushable,
            omni_resistant: self.omni_crush_resistant,
            splash_bps: (max_splash * 10).clamp(0, 4_000),
        }
    }
}
#[derive(Clone)]
struct Entry {
    craters: [u8; 3],
    fallback_death: Option<i32>,
    free_unit: Option<String>,
    accepts_cargo: bool,
    infantry_power: i32,
    can_teleport: bool,
    overpowerable: Option<bool>,
    deposit_at: Vec<String>,
    /// Uppercased `Owner=` list for projecting native and captured production.
    pub(crate) owners: Vec<String>,
    levels: [Stats; 3],
    modes: Vec<[Slot; 2]>,
    stage_times: [Vec<u32>; 2],
    required: Vec<String>,
    access: prerequisites::Access,
    specials: Vec<String>,
}

#[derive(Default)]
pub struct Book {
    groups: prerequisites::Groups,
    pad_aircraft: Vec<String>,
    pub(crate) tech: PublicTech,
    modes: technology::Modes,
    products: Vec<String>,
    pub registered: BTreeMap<String, &'static str>,
    ground_for_building: [bool; 12],
    spawns: BTreeMap<String, Spawn>,
    fleets: BTreeMap<String, spawn::Fleet>,
    fragments: BTreeMap<String, modes::Fragments>,
    yards: BTreeMap<String, String>,
    base_units: Vec<String>,
    crates: BTreeMap<String, bool>,
    pub support: crate::support::SupportRules,
    pub low_power: [i32; 3],
    pub disguises: Vec<String>,
    pub building_red: i32,
    /// Highest reported enemy health that one engineer may plan to capture.
    pub engineer_ceiling: i32,
    pub shelter: Fortification,
    pub refund_rate: i32,
    pub spy_percent: i32,
    pub survivors: [i32; 3],
    pub crew: [String; 3],
    pub ore: i32,
    pub gems: i32,
    rider_bonus: i32,
    rider_power: i32,
    pub multi: i32,
    pub gather: i32,
    pub harvesters_per_refinery: [usize; 3],
    crews: BTreeMap<String, crew::Crew>,
    pub mines: crew::MineRules,
    pub radiation: Option<radiation::Radiation>,
    pub builds: i32,
    pub live: BTreeMap<String, Quote>,
    entries: BTreeMap<String, Entry>,
    pub digest: String,
    pub source: String,
    pub veteran_ratio: i32,
    pub build_speed: i32,
    /// General passive acquisition delay in frames, unknown in fallback mode.
    pub normal_targeting_delay: i32,
    pub repair_step: i32,
    pub spy_blackout: u32,
    pub shield_blackout: u32,
    pub repair_period: i32,
    pub repair_percent: i32,
    catalog: Catalog,
}

#[derive(Default)]
pub struct Fortification {
    pub infantry_rof: f32,
    pub tank_rof: f32,
    infantry_damage: i32,
    tank_damage: i32,
    range: i32,
    bonus: i32,
}
impl Fortification {
    pub fn adjust(&self, mut gun: Slot, tank: bool, people: i32) -> Slot {
        if people <= 0 {
            return Slot::default();
        }
        let (tof, power) = if tank {
            (self.tank_rof, self.tank_damage)
        } else {
            (self.infantry_rof, self.infantry_damage)
        };
        if gun.reload > 0 {
            let grouped = if tank {
                gun.reload
            } else {
                gun.reload / people
            };
            gun.reload = if tof > 0. {
                (f64::from(grouped) / f64::from(tof)) as i32
            } else {
                grouped
            };
            gun.reload = gun.reload.clamp(1, 10000);
        }
        gun.base = scaled(gun.base, power);
        gun.range = if tank {
            (gun.range + self.bonus).clamp(0, 128 * SCALE)
        } else {
            self.range
        };
        gun.min = gun.min.min(gun.range);
        gun
    }
    /// Homogeneous crew proxy. One effective shooter, no second multiplication by headcount.
    pub fn manned(&self, mut site: Stats, crew: Stats, people: i32) -> Stats {
        if site.bunker && crew.bunker_fit && people == 1 {
            site.primary = self.adjust(crew.primary, true, 1);
            site.secondary = self.adjust(crew.secondary, true, 1);
        } else if site.can_occupy
            && site.occupy_fire
            && crew.occupier
            && people > 0
            && people <= site.capacity
        {
            site.primary = self.adjust(crew.occupy, false, people);
            site.secondary = Slot::default();
        } else {
            return site;
        }
        site.price = site
            .price
            .saturating_add(crew.price * people.clamp(1, 64))
            .min(100000);
        site.cost_known = true;
        site
    }
}

#[derive(Default, Clone, Copy)]
pub struct Quote {
    pub price: Option<i32>,
    pub power: Option<i32>,
    pub frames: Option<i32>,
    /// Width and height of a house.
    pub footprint: Option<(i32, i32)>,
}
#[derive(Default)]
pub struct Sources {
    pub base: Option<PathBuf>,
    pub art: Option<PathBuf>,
    pub layers: Vec<PathBuf>,
}
fn base_stats(s: &Section, building: bool, air: bool) -> Stats {
    let mut immune = 0;
    for (k, mask, default) in [
        ("ImmuneToRadiation", RAD, false),
        ("ImmuneToPsionicWeapons", PSY, building),
        ("ImmuneToPoison", POISON, false),
        ("ImmuneToPsionics", CONTROL, building),
    ] {
        if yes(s, k, default) {
            immune |= mask;
        }
    }
    if !yes(s, "Parasiteable", !building) {
        immune |= DRONE;
    }
    Stats {
        mode: modes::Selection::parse(s, building),
        control_slots: 0,
        organic: yes(s, "Organic", false) || yes(s, "Unnatural", false),
        control_limit: fixed(s, "MindControlRangeLimit", SCALE, 0).clamp(0, 128 * SCALE),
        body_known: value(s, "Strength", 0) > 0
            && ARMORS
                .iter()
                .any(|a| a.eq_ignore_ascii_case(field(s, "Armor"))),
        price: value(s, "Cost", 0).max(0),
        cost_known: s.contains_key("Cost"),
        full: value(s, "Strength", 1).max(1),
        speed: (value(s, "Speed", 0).clamp(0, 100) * 256 / 100).min(255),
        jumpjet_speed: value(s, "JumpjetSpeed", value(s, "JumpJetSpeed", 0)).clamp(0, 255),
        suppression: value(s, "SuppressionThreshold", 0).max(0),
        occupier: yes(s, "Occupier", false)
            && !yes(s, "Engineer", false)
            && !yes(s, "Agent", false),
        can_occupy: yes(s, "CanBeOccupied", false),
        occupy_fire: yes(s, "CanOccupyFire", false),
        capacity: value(s, "MaxNumberOccupants", 0).clamp(0, 255),
        occupy: Slot::default(),
        bunker: yes(s, "Bunker", false),
        bunker_fit: false,
        turret: yes(s, "Turret", false),
        // FacingClass clamps above 127 and interprets the shifted low byte
        // as signed. A non-positive rate has no animated turning phase.
        rot: i32::from((value(s, "ROT", 0).min(127) as i8).max(0)),
        burst_delays: [-1; 4],
        refund_base: value(s, "Soylent", 0).max(0),
        multiplier: fixed(s, "BuildTimeMultiplier", 1000, 1000).clamp(1, 100000),
        storage: value(s, "Storage", 0).clamp(0, 1000),
        unsellable: yes(s, "Unsellable", false),
        free_unit: !matches!(field(s, "FreeUnit"), "" | "none" | "<none>"),
        train_time: None,
        grinder: yes(s, "Grinding", false),
        crush: yes(s, "Crusher", false),
        omni_crush: yes(s, "OmniCrusher", false),
        omni_crush_resistant: yes(s, "OmniCrushResistant", false),
        crushable: yes(s, "Crushable", false),
        deployed_crushable: yes(s, "DeployedCrushable", true),
        vehicle_bay: yes(s, "WeaponsFactory", false),
        factory: match field(s, "Factory") {
            "BuildingType" => "building",
            "InfantryType" => "infantry",
            "UnitType" if yes(s, "Naval", false) => "naval",
            "UnitType" => "vehicle",
            "AircraftType" => "aircraft",
            _ => "",
        },
        units_cost: fixed(s, "UnitsCostBonus", 1000, 1000).clamp(0, 10000),
        detector: yes(s, "DetectDisguise", false),
        docks: value(s, "NumberOfDocks", 0).clamp(0, 32),
        ammo: value(s, "Ammo", -1).clamp(-1, 128),
        pad_cycle: 0,
        deployer: yes(s, "Deployer", false) || yes(s, "IsSimpleDeployer", false),
        deploy_fire: (yes(s, "Deployer", false) || yes(s, "IsSimpleDeployer", false))
            && yes(s, "DeployFire", false),
        deployed: Slot::default(),
        income: value(s, "ProduceCashAmount", 0).clamp(0, 100000),
        startup: value(s, "ProduceCashStartup", 0).clamp(0, 100000),
        crewed: yes(s, "Crewed", false),
        frequency: value(s, "ProduceCashDelay", 0).clamp(0, 100000),
        detect_range: value(s, "DetectDisguiseRange", 0).clamp(0, 255),
        disguised_still: yes(s, "DisguiseWhenStill", false) && yes(s, "CanDisguise", false),
        engineer: yes(s, "Engineer", false),
        spy: yes(s, "Agent", false) && yes(s, "Infiltrate", false),
        spyable: yes(s, "Spyable", false),
        demolition: yes(s, "C4", false),
        naval: yes(s, "Naval", false),
        amphibious: matches!(
            field(s, "MovementZone"),
            "Amphibious" | "AmphibiousCrusher" | "AmphibiousDestroyer"
        ) || field(s, "SpeedType") == "Hover",
        aircraft: air,
        sight: value(s, "Sight", 5).clamp(0, 100),
        power: value(s, "Power", 0),
        powered: yes(s, "Powered", false),
        air: air || yes(s, "BalloonHover", false) || yes(s, "HoverAttack", false),
        missile_spawn: air && yes(s, "MissileSpawn", false) && yes(s, "Spawned", false),
        mobile_fire: yes(s, "MobileFire", true),
        opportunity: yes(s, "OpportunityFire", false),
        passive: yes(s, "CanPassiveAquire", true),
        trainable: yes(s, "Trainable", !building),
        size: value(s, "Size", 1).max(0),
        seats: value(s, "Passengers", 0).max(0),
        size_limit: value(s, "SizeLimit", 1).max(0),
        ifv_mode: value(s, "IFVMode", 0).clamp(0, 63),
        gunner: yes(s, "Gunner", false),
        sensors_sight: value(s, "SensorsSight", 0).clamp(0, 255),
        airstrike_team: value(s, "AirstrikeTeam", 0).clamp(0, 32),
        airstrike_recharge: value(s, "AirstrikeRechargeTime", 0).clamp(0, 100_000),
        adjacent: value(s, "Adjacent", 1).clamp(-1, 64),
        base_normal: yes(s, "BaseNormal", true),
        footprint: (1, 1),
        building,
        construction_yard: yes(s, "ConstructionYard", false),
        explodes: yes(s, "Explodes", false),
        repair: yes(s, "UnitRepair", false),
        click_repair: building && yes(s, "Repairable", true) && yes(s, "ClickRepairable", true),
        capturable: yes(s, "Capturable", false),
        gate: building && yes(s, "Gate", false),
        critical: !yes(s, "Insignificant", false),
        dont_score: yes(s, "DontScore", false),
        unit_like_building: false,
        primary: Slot::default(),
        secondary: Slot::default(),
        death: Slot::default(),
        veteran: 0,
        armor: ARMORS
            .iter()
            .position(|&a| a.eq_ignore_ascii_case(field(s, "Armor")))
            .unwrap_or(0),
        immune,
        firepower: 1000,
        rof: 1000,
    }
}

impl Book {
    /// Without a rules catalogue an offer can validate a present unit's
    /// action. It must never authorize speculative purchases or rides.
    pub(crate) fn entry_by_offer(&self) -> bool {
        self.entries.is_empty()
    }

    /// Rival buildings only. A rounded health band must fit completely
    /// under the one-engineer threshold. Neutral sites have separate rules.
    pub(crate) fn single_engineer(&self, hp: Option<i32>) -> bool {
        hp.is_some_and(|value| (1..=self.engineer_ceiling).contains(&value))
    }
    pub fn load(src: &Sources, overlay: Option<&Value>) -> io::Result<Self> {
        let Some(file) = &src.base else {
            if src.art.is_some() || !src.layers.is_empty() {
                return Err(bad("rule layers need --rules"));
            }
            return Ok(Self::default());
        };
        if src.layers.len() > 8 {
            return Err(bad("too many layers"));
        }
        let mut ini = Ini::new();
        let mut art = Ini::new();
        let mut hash = Sha256::new();
        let data = read(file)?;
        merge(&mut ini, &data)?;
        let source = format!("{:x}", Sha256::digest(&data));
        hash.update(source.as_bytes());
        for path in &src.layers {
            let bytes = read(path)?;
            hash.update(Sha256::digest(&bytes));
            merge(&mut ini, &bytes)?;
        }
        if let Some(layer) = overlay {
            for (name, keys) in layer.as_object().ok_or_else(|| bad("map overrides"))? {
                let s = ini.entry(name.to_owned()).or_default();
                for (key, value) in keys.as_object().ok_or_else(|| bad("map keys"))? {
                    s.insert(
                        key.to_owned(),
                        value.as_str().ok_or_else(|| bad("map value"))?.to_owned(),
                    );
                }
            }
            hash.update(serde_json::to_vec(layer)?);
        }
        if let Some(path) = &src.art {
            let bytes = read(path)?;
            hash.update(Sha256::digest(&bytes));
            merge(&mut art, &bytes)?;
        }
        let mut book = Self::compile(&ini, &art)?;
        book.source = source;
        book.digest = format!("{:x}", hash.finalize());
        Ok(book)
    }
    fn compile(ini: &Ini, art: &Ini) -> io::Result<Self> {
        let g = ini.get("General").ok_or_else(|| bad("missing General"))?;
        let mut book = Self {
            groups: prerequisites::Groups::read(g),
            pad_aircraft: prerequisites::codes(g, "PadAircraft"),
            radiation: radiation::Radiation::read(ini),
            support: crate::support::SupportRules::read(ini),
            base_units: field(g, "BaseUnit")
                .split(',')
                .take(3)
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .map(str::to_owned)
                .collect(),
            veteran_ratio: fixed(g, "VeteranRatio", 1000, 3000).clamp(0, 100000),
            build_speed: fixed(g, "BuildSpeed", 1000, FALLBACK_BUILD_SPEED).clamp(1, 100000),
            normal_targeting_delay: value(
                g,
                "NormalTargetingDelay",
                FALLBACK_NORMAL_TARGETING_DELAY,
            )
            .clamp(0, 10_000),
            repair_step: value(g, "RepairStep", 8).max(0),
            spy_blackout: value(g, "SpyPowerBlackout", 0).clamp(0, 200000) as u32,
            shield_blackout: value(g, "ForceShieldBlackoutDuration", 0).clamp(0, 200000) as u32,
            repair_period: ((real(field(g, "RepairRate")).unwrap_or(FALLBACK_REPAIR_RATE) * 900.)
                as i32)
                .clamp(1, 100000),
            repair_percent: fixed(g, "RepairPercent", 1000, FALLBACK_REPAIR_PERCENT)
                .clamp(0, 100000),
            ..Self::default()
        };
        book.refund_rate = fixed(g, "RefundPercent", 1000, FALLBACK_REFUND_PERCENT).clamp(0, 1000);
        book.spy_percent = fixed(g, "SpyMoneyStealPercent", 100, 0).clamp(0, 100);
        book.survivors = [
            ("AlliedSurvivorDivisor", 500),
            ("SovietSurvivorDivisor", 250),
            ("ThirdSurvivorDivisor", 750),
        ]
        .map(|(key, default)| value(g, key, default).clamp(0, 1000000));
        book.crew = ["AlliedCrew", "SovietCrew", "ThirdCrew"].map(|key| field(g, key).to_owned());
        book.building_red = fixed(g, "ConditionRed", 100, FALLBACK_CONDITION_RED).clamp(0, 100);
        // Enemy health rounds down to a five-point band. Only an explicit
        // single-engineer rule can authorize a purchase above ConditionRed.
        book.engineer_ceiling = if ini
            .get("MultiplayerDialogSettings")
            .is_some_and(|s| !yes(s, "MultiEngineer", true))
        {
            100
        } else {
            let visual = ini.get("AudioVisual").unwrap_or(g);
            fixed(visual, "ConditionRed", 100, book.building_red)
                .clamp(0, 100)
                .saturating_sub(5)
                .max(0)
        };
        let empty = Section::new();
        let combat = ini.get("CombatDamage").unwrap_or(&empty);
        let rate = |k| real(field(combat, k)).unwrap_or(1.).clamp(0., 100.) as f32;
        book.rider_bonus = value(combat, "OpenToppedRangeBonus", 0).clamp(-64, 64) * SCALE;
        book.rider_power = fixed(combat, "OpenToppedDamageMultiplier", 1000, 1000).clamp(0, 10000);
        book.shelter = Fortification {
            infantry_rof: rate("OccupyROFMultiplier"),
            tank_rof: rate("BunkerROFMultiplier"),
            infantry_damage: fixed(combat, "OccupyDamageMultiplier", 1000, 1000).clamp(0, 10000),
            tank_damage: fixed(combat, "BunkerDamageMultiplier", 1000, 1000).clamp(0, 10000),
            range: fixed(
                combat,
                "OccupyWeaponRange",
                SCALE,
                FALLBACK_OCCUPY_WEAPON_RANGE,
            )
            .clamp(0, 128 * SCALE),
            bonus: fixed(combat, "BunkerWeaponRangeBonus", SCALE, 0).clamp(-64 * SCALE, 64 * SCALE),
        };
        book.multi = fixed(g, "MultipleFactory", 1000, 1000).clamp(10, 10000);
        book.low_power = [
            fixed(g, "LowPowerPenaltyModifier", 1000, 1000).clamp(0, 10000),
            fixed(g, "MinLowPowerProductionSpeed", 1000, 500).clamp(1, 1000),
            fixed(g, "MaxLowPowerProductionSpeed", 1000, 800).clamp(1, 1000),
        ];
        book.disguises = field(g, "DefaultMirageDisguises")
            .split(',')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .take(128)
            .map(str::to_owned)
            .collect();
        book.gather =
            value(g, "HarvesterLoadRate", FALLBACK_HARVESTER_LOAD_RATE).clamp(1, 100) * 9 + 1;
        // Official AI staffing is a prior, not a production constraint.
        for (rate, item) in book
            .harvesters_per_refinery
            .iter_mut()
            .zip(field(g, "HarvestersPerRefinery").split(','))
        {
            *rate = item
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n <= 12)
                .unwrap_or(0);
        }
        book.builds = fixed(g, "BuildupTime", 900, FALLBACK_BUILDUP_TIME).clamp(0, 5000);
        book.ore = ini
            .get("Riparius")
            .map_or(FALLBACK_ORE_VALUE, |s| {
                value(s, "Value", FALLBACK_ORE_VALUE)
            })
            .clamp(0, 10000);
        book.gems = ini
            .get("Cruentus")
            .map_or(FALLBACK_GEM_VALUE, |s| {
                value(s, "Value", FALLBACK_GEM_VALUE)
            })
            .clamp(0, 10000);
        for (k, label) in [
            "Clear", "Road", "Water", "Rock", "Wall", "Tiberium", "Beach", "Rough", "Ice",
            "Railroad", "Tunnel", "Weeds",
        ]
        .iter()
        .enumerate()
        {
            book.ground_for_building[k] = ini
                .get(*label)
                .map_or(k < 2, |s| yes(s, "Buildable", false));
        }
        for reg in [
            "InfantryTypes",
            "VehicleTypes",
            "AircraftTypes",
            "BuildingTypes",
        ] {
            let codes = ini.get(reg).ok_or_else(|| bad("missing type register"))?;
            for code in codes.values() {
                book.registered.entry(code.clone()).or_insert(reg);
                if book.registered.len() > 4096 {
                    return Err(bad("type limit"));
                }
                if book.entries.contains_key(code) {
                    continue;
                }
                if book.entries.len() >= 4096 {
                    return Err(bad("type limit"));
                }
                let Some(s) = ini.get(code) else { continue };
                let mut a = base_stats(s, reg == "BuildingTypes", reg == "AircraftTypes");
                if a.aircraft && a.ammo == 1 && yes(s, "AirportBound", false) {
                    // The docking timer uses minutes at 900 simulation frames/minute.
                    a.pad_cycle = fixed(s, "ReloadRate", 900, fixed(g, "ReloadRate", 900, 0))
                        .clamp(0, 90_000);
                }
                a.mode.infantry = reg == "InfantryTypes";
                if let Some(crew) = crew::Crew::read(s, ini) {
                    book.crews.insert(code.clone(), crew);
                }
                if reg == "VehicleTypes" {
                    a.burst_delays = std::array::from_fn(|i| {
                        value(s, &format!("BurstDelay{i}"), -1).clamp(-1, 100000)
                    });
                }
                a.mode.delay = value(combat, "IvanTimedDelay", 0).clamp(0, 100000);
                a.mode.spy_special = ini
                    .get("AI")
                    .is_some_and(|section| has(section, "BuildTech", code))
                    || s.get("SuperWeapon").is_some_and(|k| {
                        ini.get("SuperWeaponTypes")
                            .is_some_and(|list| list.values().any(|id| id == k))
                    });
                a.crushable = yes(s, "Crushable", reg == "InfantryTypes");
                if let Some(image) = art.get(s.get("Image").unwrap_or(code)) {
                    let shape = field(image, "Foundation").to_ascii_lowercase();
                    if let Some((x, y)) = shape.trim_end_matches("refinery").split_once('x') {
                        // Do not mistake the 1x1 missing-art fallback for a
                        // confirmed undeployer. Stock construction yards are 4x4.
                        a.unit_like_building = x == "1"
                            && y == "1"
                            && !matches!(field(s, "UndeploysInto"), "" | "none" | "<none>");
                        a.footprint = (
                            x.parse::<i32>().unwrap_or(1).clamp(1, 32),
                            y.parse::<i32>().unwrap_or(1).clamp(1, 32),
                        );
                    }
                }
                // Stock tracking counts e.g. an unpacked slave miner as a
                // vehicle even at 2x2. Its special long-game gate is separate.
                if a.building
                    && let Some(vehicle) = s.get("UndeploysInto")
                {
                    let known = book.registered.get(vehicle) == Some(&"VehicleTypes");
                    a.unit_like_building = known
                        && (a.unit_like_building
                            || ini
                                .get(vehicle)
                                .is_some_and(|v| yes(v, "ResourceGatherer", false)));
                }
                let slot = |key: &str, alternate: &str| {
                    Slot::parse(
                        ini,
                        s.get(key)
                            .or_else(|| s.get(alternate))
                            .map_or("", String::as_str),
                    )
                };
                let turret = value(s, "TurretCount", 0) > 0;
                let (first, second, ef, es) = if turret {
                    ("Weapon1", "Weapon2", "EliteWeapon1", "EliteWeapon2")
                } else {
                    ("Primary", "Secondary", "ElitePrimary", "EliteSecondary")
                };
                let empty = yes(s, "ClearAllWeapons", false);
                if !empty
                    && let Some(f) = modes::Fragments::parse(
                        ini,
                        field(s, first),
                        s.get(ef).map_or(field(s, first), String::as_str),
                    )
                {
                    book.fragments.insert(code.clone(), f);
                }
                if !empty {
                    a.primary = slot(first, first);
                }
                // Capacity belongs to the rookie host's capture manager.
                // A new passenger/elite slot does not create another manager.
                if a.primary.effect == Effect::Control {
                    a.control_slots = a.primary.base.clamp(0, 32) as u8;
                }
                a.occupy = if s.contains_key("OccupyWeapon") {
                    slot("OccupyWeapon", first)
                } else {
                    a.primary
                };
                a.bunker_fit = reg == "VehicleTypes"
                    && yes(s, "Bunkerable", true)
                    && a.turret
                    && !field(s, "SpeedType").eq_ignore_ascii_case("Hover")
                    && a.primary.range > 0
                    && !a.air;
                let deploy_index = value(s, "DeployFireWeapon", 1);
                if a.deployer && !empty {
                    a.deployed = match deploy_index {
                        0 => a.primary,
                        1 => slot(second, second),
                        _ => Slot::default(),
                    };
                }
                if !empty && !a.gunner && !yes(s, "Deployer", false) && !yes(s, "DeployFire", false)
                {
                    a.secondary = slot(second, second);
                }
                a.death = Slot::parse(ini, field(s, "DeathWeapon"));
                if (a.primary.spawner || a.secondary.spawner)
                    && let Some(spawn) = Spawn::parse(ini, s)
                {
                    book.spawns.insert(code.clone(), spawn);
                }
                if let Some(f) = spawn::Fleet::parse(ini, s) {
                    book.fleets.insert(code.clone(), f);
                }
                let death_scale = fixed(s, "DeathWeaponDamageModifier", 1000, 1000);
                let fallback_death =
                    (!ini.contains_key(field(s, "DeathWeapon"))).then_some(death_scale);
                a.death.base = scaled(a.death.base, death_scale);
                let mut levels = [a; 3];
                for (idx, key) in [(1, "VeteranAbilities"), (2, "EliteAbilities")] {
                    let mut level = a;
                    level.veteran = if idx == 1 { 1 } else { 3 };
                    if idx == 2 {
                        if a.deployer && !empty {
                            level.deployed = match deploy_index {
                                0 => slot(ef, first),
                                1 => slot(es, second),
                                _ => Slot::default(),
                            };
                        }
                        if !empty && s.contains_key(ef) {
                            level.primary = slot(ef, first);
                        }
                        level.occupy = if s.contains_key("EliteOccupyWeapon") {
                            slot("EliteOccupyWeapon", ef)
                        } else {
                            level.primary
                        };
                        if !empty
                            && !a.gunner
                            && !yes(s, "Deployer", false)
                            && !yes(s, "DeployFire", false)
                            && s.contains_key(es)
                        {
                            level.secondary = slot(es, second);
                        }
                    }
                    let active = |tag: &str| has(s, key, tag) || has(s, "VeteranAbilities", tag);
                    if active("STRONGER") {
                        level.full = scaled(a.full, fixed(g, "VeteranArmor", 1000, 1000)).max(1);
                    }
                    if active("FASTER") {
                        level.speed =
                            scaled(a.speed, fixed(g, "VeteranSpeed", 1000, 1000)).min(255);
                    }
                    if active("FIREPOWER") {
                        level.firepower = fixed(g, "VeteranCombat", 1000, 1000).clamp(0, 10000);
                    }
                    if active("ROF") {
                        level.rof = fixed(g, "VeteranROF", 1000, 1000).clamp(1, 10000);
                    }
                    if active("RADIMMUNE") {
                        level.immune |= RAD;
                    }
                    level.explodes |= active("EXPLODES");
                    levels[idx] = level;
                }
                // Suicide short-circuits ordinary fire. DeathWeapon overrides
                // the currently numbered slot, with the global half-Strength
                // fallback only for confirmed unarmed types.
                for level in &mut levels {
                    level.explodes |= level.primary.suicide;
                    if level.explodes
                        && let Some(factor) = fallback_death
                    {
                        if level.primary.ground || level.primary.air {
                            level.death = level.primary;
                            level.death.base = scaled(level.primary.base, factor);
                        } else if empty || matches!(field(s, first), "" | "none" | "<none>") {
                            level.death = Slot::parse(ini, field(combat, "DeathWeapon"));
                            level.death.base = a.full / 2;
                        }
                    }
                }
                let mut modes = vec![];
                if !empty && (a.gunner || a.mode.gattling) {
                    let slots = value(s, "WeaponCount", 0).clamp(0, 64);
                    let limit = if a.mode.gattling {
                        slots.min(2 * value(s, "WeaponStages", 1).clamp(0, 32))
                    } else {
                        slots
                    };
                    for i in 1..=limit {
                        let k = format!("Weapon{i}");
                        let e = format!("EliteWeapon{i}");
                        modes.push([slot(&k, &k), slot(&e, &k)]);
                    }
                }
                let required = field(s, "Prerequisite")
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .take(64)
                    .map(str::to_ascii_uppercase)
                    .collect();
                let specials = ["SuperWeapon", "SuperWeapon2"]
                    .into_iter()
                    .filter_map(|k| s.get(k))
                    .filter(|v| !v.is_empty() && v.as_str() != "none")
                    .cloned()
                    .collect();
                let owners = field(s, "Owner")
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .take(64)
                    .map(str::to_ascii_uppercase)
                    .collect();
                book.entries.insert(
                    code.clone(),
                    Entry {
                        fallback_death,
                        free_unit: a.free_unit.then(|| field(s, "FreeUnit").to_owned()),
                        can_teleport: yes(s, "Teleporter", false),
                        overpowerable: s
                            .contains_key("Overpowerable")
                            .then(|| yes(s, "Overpowerable", false)),
                        accepts_cargo: yes(s, "DockUnload", false) && a.docks == 1,
                        infantry_power: if a.building
                            && a.seats > 0
                            && yes(s, "InfantryAbsorb", false)
                        {
                            value(s, "ExtraPower", 0).max(0)
                        } else {
                            0
                        },
                        deposit_at: if yes(s, "Harvester", false) {
                            field(s, "Dock")
                                .split(',')
                                .map(str::trim)
                                .filter(|x| !x.is_empty())
                                .take(32)
                                .map(str::to_owned)
                                .collect()
                        } else {
                            Vec::new()
                        },
                        craters: std::array::from_fn(|i| {
                            let key = if i == 2 && s.contains_key(ef) {
                                ef
                            } else {
                                first
                            };
                            clearance::expected(ini, art, field(s, key), levels[i])
                        }),
                        levels,
                        // Building mission visits do not share the vehicle clock.
                        stage_times: if reg == "VehicleTypes" && turret && a.gattling() {
                            modes::stage_times(s, modes.len())
                        } else {
                            Default::default()
                        },
                        modes,
                        required,
                        owners,
                        access: prerequisites::Access::read(s),
                        specials,
                    },
                );
            }
        }
        if let Some(types) = ini.get("OverlayTypes") {
            for code in types.values().take(4096) {
                if let Some(row) = ini.get(code)
                    && yes(row, "Crate", false)
                {
                    book.crates.insert(
                        code.clone(),
                        field(row, "Land").eq_ignore_ascii_case("water"),
                    );
                }
            }
        }
        for code in field(g, "BaseUnit").split(',').map(str::trim).take(128) {
            let Some(entry) = ini.get(code) else { continue };
            let yard = field(entry, "DeploysInto");
            if book.known(code)
                && book.known(yard)
                && ini
                    .get(yard)
                    .is_some_and(|s| yes(s, "ConstructionYard", false))
            {
                book.yards.insert(code.to_owned(), yard.to_owned());
            }
        }
        if book.entries.is_empty() {
            return Err(bad("no registered types"));
        }
        book.mines = crew::MineRules::read(ini, g, &book);
        book.products = book
            .entries
            .iter()
            .filter(|(_, e)| {
                !e.required.is_empty() || e.access.level >= 0 && e.levels[0].cost_known
            })
            .map(|(k, _)| k.clone())
            .collect();
        let catalog = Catalog::build(&book);
        book.catalog = catalog;
        Ok(book)
    }
    /// Only the first three slots count in stock short games, including
    /// base units whose deployment action is currently unavailable.
    pub fn base_unit(&self, code: &str) -> bool {
        if self.entries.is_empty() {
            fallback::base_unit(code)
        } else {
            self.base_units.iter().any(|id| id == code)
        }
    }
    pub fn buildable_land(&self, k: u8) -> bool {
        if self.entries.is_empty() {
            fallback::buildable_land(k)
        } else {
            self.ground_for_building
                .get(k as usize)
                .copied()
                .unwrap_or(false)
        }
    }
    /// Nominal generator bonus per soldier. This reveals no occupied slots.
    pub(crate) fn infantry_power(&self, code: &str) -> i32 {
        self.entries.get(code).map_or(0, |e| e.infantry_power)
    }
    pub fn known(&self, code: &str) -> bool {
        self.entries.contains_key(code)
    }
    pub fn spawn(&self, code: &str) -> Option<&Spawn> {
        self.spawns.get(code)
    }
    pub fn teleporter(&self, code: &str) -> bool {
        self.entries.get(code).is_some_and(|v| v.can_teleport)
    }

    /// A partial rules fixture may omit this property. An explicit denial
    /// must still override the stock defense table.
    pub(crate) fn overpowerable(&self, code: &str) -> Option<bool> {
        self.entries.get(code)?.overpowerable
    }
    /// A single unloading point listed by the harvester. Radio reservations
    /// and observation of a clear pad must still be checked by the caller.
    pub fn deposits_at(&self, unit: &str, depot: &str) -> bool {
        self.entries.get(depot).is_some_and(|e| e.accepts_cargo)
            && self
                .entries
                .get(unit)
                .is_some_and(|e| e.deposit_at.iter().any(|d| d == depot))
    }
    pub fn free_unit(&self, code: &str) -> Option<&str> {
        let gift = self.entries.get(code)?.free_unit.as_deref()?;
        self.known(gift).then_some(gift)
    }
    pub fn yard_for(&self, code: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return fallback::yard_for(code);
        }
        self.yards.get(code).map(String::as_str)
    }
    pub fn water_crate(&self, overlay: &str) -> Option<bool> {
        if self.entries.is_empty() {
            return fallback::water_crate(overlay);
        }
        self.crates.get(overlay).copied()
    }
    pub fn supports(&self, code: &str, timer: &str) -> bool {
        if let Some(e) = self.entries.get(code) {
            return e.specials.iter().any(|s| s == timer);
        }
        self.entries.is_empty() && fallback::supports(code, timer)
    }
    /// Deployed crew mine host: discovered from the loaded rules, or the
    /// documented fallback prior when no rules are loaded.
    pub fn mine_host(&self, code: &str) -> bool {
        if self.entries.is_empty() {
            fallback::mine_host(code)
        } else {
            self.mines.host.as_deref() == Some(code)
        }
    }
    /// Shared building and vehicle repair fee. Integer shares precede
    /// the fraction. Per-mille arithmetic can overestimate a retail step
    /// by one on a floating-point boundary. Use it as a budget estimate.
    pub(crate) fn repair_charge(&self, s: Stats) -> i64 {
        let steps = (s.full / self.repair_step.max(1)).max(1);
        let share = i64::from(s.price.max(0) / steps);
        (share * i64::from(self.repair_percent.max(0)) / 1000).max(1)
    }
    pub fn refund(&self, s: Stats) -> Option<i32> {
        if s.unsellable || !s.cost_known || self.refund_rate == 0 {
            return None;
        }
        Some(if s.refund_base > 0 {
            s.refund_base
        } else {
            s.price * self.refund_rate / 1000
        })
    }
    pub fn requires(&self, code: &str, other: &str) -> bool {
        self.entries.get(code).is_some_and(|e| {
            self.requirements(code, e)
                .iter()
                .any(|k| k.eq_ignore_ascii_case(other))
        })
    }
    pub fn profile(&self, o: Object) -> Stats {
        self.get(
            o.code,
            o.category,
            num(o.raw, "veterancy").unwrap_or(0),
            None,
        )
    }
    pub fn uses_price_priors(&self) -> bool {
        self.entries.is_empty() && !self.live.values().any(|q| q.price.is_some())
    }

    pub fn get(&self, code: &str, category: &str, rank: i32, rider: Option<&str>) -> Stats {
        let mut s = self.raw(code, category, rank, rider);
        if let Some(q) = self.live.get(code) {
            if let Some(price) = q.price {
                s.cost_known = true;
                s.price = price;
            }
            if let Some(p) = q.power {
                s.power = p;
            }
            s.train_time = q.frames;
            if let Some(size) = q.footprint {
                s.footprint = size;
            }
        }
        s
    }
    fn raw(&self, code: &str, category: &str, rank: i32, rider: Option<&str>) -> Stats {
        let Some(entry) = self.entries.get(code) else {
            if self.entries.is_empty() {
                return fallback(code, category);
            }
            let mut unknown = base_stats(
                &Section::new(),
                category == "building",
                category == "aircraft",
            );
            unknown.full = 100;
            unknown.trainable = false;
            unknown.base_normal = false;
            return unknown;
        };
        let mut s = entry.levels[match rank {
            3 => 2,
            1 => 1,
            _ => 0,
        }];
        if s.gunner
            && let Some(rider) = rider
        {
            s.primary = self
                .entries
                .get(rider)
                .and_then(|g| entry.modes.get(g.levels[0].ifv_mode as usize))
                .map_or_else(Slot::default, |pair| pair[usize::from(rank == 3)]);
            s.explodes |= s.primary.suicide;
            if let Some(factor) = entry.fallback_death
                && s.explodes
            {
                s.death = s.primary;
                s.death.base = scaled(s.death.base, factor);
            }
        } else if s.mode.open
            && let Some(rider) = rider
            && let Some(armed) = self.rider(
                s,
                self.raw(rider, "infantry", if s.fortress() { 0 } else { rank }, None),
            )
        {
            if s.fortress() {
                // The rider fires from an independent weapon slot. The
                // chassis's rank cannot promote the embarked infantry.
                s.firepower = armed.firepower;
                s.rof = armed.rof;
            }
            s.primary = armed.primary;
            if s.secondary.base <= 0 {
                s.secondary = armed.secondary;
            }
        }
        s
    }
}

// Unconfigured public play only. These coarse category priors are never used
// to override an explicit profile or to grant an order. They live in the
// documented fallback prior table shared with `Catalog::fallback()`.
fn fallback(code: &str, category: &str) -> Stats {
    fallback::stats(code, category)
}

#[cfg(test)]
mod scenarios;
#[cfg(test)]
pub(crate) mod tests;
