//! Single public support channel. Candidate rows, timer state, observed effects and victory
//! are separate evidence. This module never issues an unobserved second click.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::Kind as TypeKind,
    world::{Cell, list, num, text},
};
use std::collections::BTreeMap;

mod airdrop;
mod chrono;
mod mutation;
mod recon;
pub(crate) use recon::camera_coverage;

#[cfg(test)]
mod tests;

type Ini = BTreeMap<String, BTreeMap<String, String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Drop,
    American,
    Nuke,
    Storm,
    Mind,
    Shield,
    Iron,
    SpyPlane,
    Reveal,
    Mutation,
    ChronoSphere,
    ChronoWarp,
}
/// Static superweapon protocol table: support code, the `Type`/`Action` pair
/// a `[SuperWeaponTypes]` row must match, and the internal planning kind.
/// This is a protocol/rule-kind mapping, not a per-map roster; unknown codes
/// are rejected by `Kind::parse`.
const KINDS: &[(&str, &str, &str, Kind)] = &[
    ("ParaDropSpecial", "ParaDrop", "ParaDrop", Kind::Drop),
    (
        "AmericanParaDropSpecial",
        "AmerParaDrop",
        "AmerParaDrop",
        Kind::American,
    ),
    ("NukeSpecial", "MultiMissile", "Nuke", Kind::Nuke),
    (
        "LightningStormSpecial",
        "LightningStorm",
        "LightningStorm",
        Kind::Storm,
    ),
    (
        "PsychicDominatorSpecial",
        "PsychicDominator",
        "PsychicDominator",
        Kind::Mind,
    ),
    (
        "ForceShieldSpecial",
        "ForceShield",
        "ForceShield",
        Kind::Shield,
    ),
    (
        "IronCurtainSpecial",
        "IronCurtain",
        "IronCurtain",
        Kind::Iron,
    ),
    ("SpyPlaneSpecial", "SpyPlane", "SpyPlane", Kind::SpyPlane),
    (
        "PsychicRevealSpecial",
        "PsychicReveal",
        "PsychicReveal",
        Kind::Reveal,
    ),
    (
        "GeneticConverterSpecial",
        "GeneticConverter",
        "GeneticConverter",
        Kind::Mutation,
    ),
    (
        "ChronoSphereSpecial",
        "ChronoSphere",
        "ChronoSphere",
        Kind::ChronoSphere,
    ),
    (
        "ChronoWarpSpecial",
        "ChronoWarp",
        "ChronoWarp",
        Kind::ChronoWarp,
    ),
];

impl Kind {
    fn camera_score(self) -> i64 {
        match self {
            Self::Reveal => 151,
            Self::SpyPlane => 150,
            _ => 0,
        }
    }

    fn parse(code: &str) -> Option<Self> {
        KINDS
            .iter()
            .find_map(|&(id, _, _, kind)| (id == code).then_some(kind))
    }
    fn types(self) -> (&'static str, &'static str) {
        KINDS
            .iter()
            .find_map(|&(_, ty, action, kind)| (kind == self).then_some((ty, action)))
            .expect("every support kind has a protocol row")
    }
}

#[derive(Default, Clone, Copy)]
struct Effect {
    radius: i32,
    scatter: i32,
    damage: i32,
    capture: i32,
    blackout: i32,
    versus: [i32; 11],
}
#[derive(Default)]
pub struct SupportRules {
    descent_frames: Option<u32>,
    cargo: airdrop::Manifest,
    effects: BTreeMap<Kind, Effect>,
    compiled: bool,
}

fn number(s: &str, max: i32) -> Option<i32> {
    let value = s.parse::<f64>().ok()?;
    (value.is_finite() && value >= 0.0 && value <= f64::from(max)).then_some(value.ceil() as i32)
}
fn effect(ini: &Ini, code: &str, k: Kind) -> Option<Effect> {
    let row = ini.get(code)?;
    let pair = k.types();
    let pre_flag = row
        .get("PreClick")
        .is_some_and(|v| !v.eq_ignore_ascii_case("no"));
    let post_flag = row
        .get("PostClick")
        .is_some_and(|v| !v.eq_ignore_ascii_case("no"));
    if row.get("Type")? != pair.0
        || row.get("Action")? != pair.1
        || row.keys().any(|key| {
            key.starts_with("SW.")
                || key.starts_with("Affects")
                || key.starts_with("Requires")
                || key.starts_with("Money.")
        })
        || pre_flag && k != Kind::ChronoSphere
        || post_flag && k != Kind::ChronoWarp
    {
        return None;
    }
    let g = ini.get("General")?;
    let n = |key: &str| number(g.get(key)?, 100000);
    let mut e = Effect::default();
    let warhead = match k {
        Kind::Drop | Kind::American => return Some(e),
        Kind::ChronoSphere | Kind::ChronoWarp => {
            e.radius = 1;
            return Some(e);
        }
        Kind::SpyPlane | Kind::Reveal => {
            let r = if k == Kind::SpyPlane {
                if row.keys().any(|key| key.starts_with("SpyPlane.")) {
                    return None;
                }
                let primary = ini.get("SPYP")?.get("Primary")?;
                ini.get(primary)?.get("Damage")?
            } else {
                ini.get("CombatDamage")?.get("PsychicRevealRadius")?
            };
            // Both retail sight paths have a limited effective radius.
            // Stencil size estimates information only, never visibility.
            let r = r.parse::<i32>().ok()?;
            if !(1..=128).contains(&r) {
                return None;
            }
            e.radius = r.min(10);
            return Some(e);
        }
        Kind::Iron => {
            e.radius = number(row.get("Range")?, 3)?;
            let duration = number(ini.get("CombatDamage")?.get("IronCurtainDuration")?, 10000)?;
            return (e.radius > 0 && duration > 32).then_some(e);
        }
        Kind::Shield => {
            e.radius = number(g.get("ForceShieldRadius")?, 10)?;
            e.blackout = n("ForceShieldBlackoutDuration")?;
            return (e.radius > 0 && n("ForceShieldDuration")? > 32).then_some(e);
        }
        Kind::Mutation => {
            // The alternate 3x3 receiver walk has different immunity rules.
            if !g.get("MutateExplosion")?.eq_ignore_ascii_case("yes")
                || g.get("InfantryMutate")? != "GENDEATH"
                || g.get("AnimToInfantry")? != crate::knowledge::BRUTE_CODE
                || row.keys().any(|key| key.starts_with("Mutate."))
            {
                return None;
            }
            let code = ini.get("SpecialWeapons")?.get("MutateExplosionWarhead")?;
            let wh = ini.get(code)?;
            if wh.get("InfDeath")? != "9"
                || wh.get("PercentAtMax")?.parse::<f64>().ok()? != 1.
                || !matches!(wh.get("CellSpread")?.parse::<i32>(), Ok(1..=12))
                || wh.keys().any(|key| key.starts_with("Affects"))
            {
                return None;
            }
            e.damage = 10000;
            code
        }
        Kind::Nuke => {
            if row.get("WeaponType")? != "NukeCarrier" {
                return None;
            }
            let payload = ini.get("NukePayload")?;
            e.damage = number(payload.get("Damage")?, 100000)?;
            payload.get("Warhead")?
        }
        Kind::Storm => {
            e.scatter = number(g.get("LightningCellSpread")?, 24)?;
            e.damage = n("LightningDamage")?;
            g.get("LightningWarhead")?
        }
        Kind::Mind => {
            e.capture = number(g.get("DominatorCaptureRange")?, 12)?;
            e.damage = n("DominatorDamage")?;
            g.get("DominatorWarhead")?
        }
    };
    let wh = ini.get(warhead)?;
    e.radius = number(wh.get("CellSpread")?, 24)?;
    let mut verses = wh.get("Verses")?.split(',').map(str::trim);
    for rate in &mut e.versus {
        let item = verses.next()?;
        let (amount, scale) = item.strip_suffix('%').map_or((item, 100.), |p| (p, 1.));
        let percent = amount.parse::<f64>().ok()? * scale;
        if !percent.is_finite() || !(0.0..=1000.0).contains(&percent) {
            return None;
        }
        *rate = percent.round() as i32;
    }
    (verses.next().is_none() && e.radius > 0 && e.damage > 0).then_some(e)
}
impl SupportRules {
    /// Nominal time from release to ground. Height, deck and acceleration
    /// can shift arrival. Always recheck actual actions and movement.
    pub fn descent(&self) -> u32 {
        self.descent_frames.unwrap_or(500)
    }
    pub fn read(ini: &Ini) -> Self {
        let effects = ini
            .keys()
            .filter_map(|code| {
                let k = Kind::parse(code)?;
                Some((k, effect(ini, code, k)?))
            })
            .collect();
        Self {
            descent_frames: airdrop::descent(ini),
            cargo: airdrop::Manifest::read(ini),
            effects,
            compiled: true,
        }
    }
    fn get(&self, kind: Kind) -> Option<Effect> {
        if !self.compiled && matches!(kind, Kind::Drop | Kind::American) {
            Some(Effect::default())
        } else {
            self.effects.get(&kind).copied()
        }
    }
}

#[derive(Default)]
pub struct Support {
    last: Option<u32>,
    observed_frame: Option<u32>,
    timers: BTreeMap<(Kind, String), (u32, i32)>,
    scatter: Option<(buro_tasks::Actor, u32, Cell)>,
    spread_until: u32,
    flight: Option<airdrop::Flight>,
    probe: recon::Probe,
    conversion: Option<mutation::Watch>,
    chrono: chrono::State,
    pending: Option<(u32, Kind, Cell)>,
    cooling: BTreeMap<Kind, u32>,
}

fn drop_cell(t: &Turn) -> Option<Cell> {
    let acceptable = |p: Cell| {
        t.map.in_playfield(p)
            && t.map.surface(p).is_some_and(|(flags, _, land)| {
                flags & (4 | 8 | 16 | 32) == 0
                    && land.is_none_or(|k| matches!(k, 0 | 1 | 5 | 7 | 9))
            })
    };
    let threatened = |p: Cell| {
        t.intel.targets.iter().any(|e| {
            e.enemy
                && e.center().d(p) <= 64
                && [e.stats.primary, e.stats.secondary, e.stats.deployed]
                    .iter()
                    .any(|w| w.base > 0 && w.air)
        })
    };
    let w = t.w;
    let candidates = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.building)
        .flat_map(|e| {
            [
                Cell(e.center().0 + 4, e.center().1),
                Cell(e.center().0 - 4, e.center().1),
                Cell(e.center().0, e.center().1 + 4),
                Cell(e.center().0, e.center().1 - 4),
            ]
        });
    candidates
        .take(48)
        .find(|&p| {
            acceptable(p)
                && t.map.visible(p)
                && t.map.walk(p)
                && !threatened(p)
                && !w.targets.values().any(|o| o.pos.d(p) < 4)
                && !w.bases.iter().any(|o| o.pos.d(p) < 4)
        })
        .or_else(|| {
            acceptable(w.rally)
                .then_some(w.rally)
                .filter(|&p| !threatened(p))
        })
}

fn allied_clear(t: &Turn, p: Cell, r: i32) -> bool {
    let v = t.w.view;
    let allies = list(v, "allies");
    // Without an ally roster, only a public 1v1 with one own and one confirmed enemy is usable.
    let players = list(v, "players");
    if !(v["allies"].is_array()
        || players.len() == 2
            && players.iter().any(|row| row["own"] == true)
            && t.intel.targets.iter().any(|e| e.enemy))
    {
        return false;
    }
    allies.len() <= 512
        && allies
            .iter()
            .all(|o| Cell::at(o).is_some_and(|q| q.d(p) > (r + 4).pow(2)))
}
fn hostile_cell(t: &Turn, p: Cell, e: Effect) -> bool {
    let safe = e.radius.max(e.capture) + e.scatter + 3;
    allied_clear(t, p, safe)
        && t.w.units.iter().all(|u| {
            if u.pos.d(p) <= safe * safe {
                return false;
            }
            let Some((previous, _, _)) = t.ids.previous.get(&t.ids.id(*u)) else {
                return true;
            };
            previous.d(p) <= u.pos.d(p) || u.pos.d(p) > (safe + 12).pow(2)
        })
        && t.w.bases.iter().all(|b| {
            let (x, y) = t.book.profile(*b).footprint;
            b.pos.d(p) > (safe + x.max(y).clamp(1, 32)).pow(2)
        })
        && t.w
            .targets
            .values()
            .filter(|o| !t.w.enemy(o.id))
            .all(|o| o.pos.d(p) > (safe + 4).pow(2))
}

fn value(t: &Turn, p: Cell, e: Effect) -> i64 {
    t.intel
        .targets
        .iter()
        .filter(|o| o.enemy && !o.stats.air && o.stats.full > 0 && o.stats.cost_known)
        .map(|o| {
            let d = o.center().d(p);
            let amount = i64::from(o.stats.price.clamp(0, 100000));
            let weight = if o.stats.building { 100 } else { 40 };
            let capture = if e.capture > 0 && d <= e.capture * e.capture && !o.stats.building {
                amount / 3
            } else {
                0
            };
            if d > e.radius * e.radius {
                return capture;
            }
            let rate = i64::from(e.versus.get(o.stats.armor).copied().unwrap_or_default());
            // Center damage discounted off-center. This score is not a guarantee of a kill.
            let hp = i64::from(o.stats.full);
            let remaining = hp * i64::from((o.object.hp.unwrap_or(100) + 5).min(100)) / 100;
            let estimate = (i64::from(e.damage) * rate / 100).min(remaining);
            let value = amount * estimate / hp;
            let falloff = if d == 0 {
                100
            } else if d <= 4 {
                65
            } else {
                25
            };
            capture.max(value * weight * falloff / 10000)
        })
        .sum()
}

fn commitments_clear(t: &Turn, plan: &Plan, p: Cell, r: i32) -> bool {
    plan.iter().all(|(_, item)| {
        let dest = match item {
            Intent::Drop(_, goal) | Intent::Route(_, goal, _) | Intent::Shell(_, goal) => {
                Some(*goal)
            }
            Intent::Interact(_, _, o) => Some(o.pos),
            Intent::Offered(action) => match text(action, "kind") {
                "move" | "attack_move" | "harvest" | "place" => Cell::at(action),
                "attack" | "capture" | "infiltrate" => {
                    t.w.targets.get(text(action, "target")).map(|o| o.pos)
                }
                _ => None,
            },
            Intent::Stance(..) => None,
        };
        dest.is_none_or(|q| q.d(p) > r * r)
    })
}

fn offensive(t: &Turn, e: Effect, plan: &Plan) -> Option<(i64, Cell)> {
    t.intel
        .targets
        .iter()
        .filter(|o| o.enemy && !o.stats.air && t.book.known(o.object.code))
        .take(96)
        .map(|o| o.center())
        .filter(|p| {
            t.map.in_playfield(*p)
                && hostile_cell(t, *p, e)
                && commitments_clear(t, plan, *p, e.radius.max(e.capture) + e.scatter + 3)
        })
        .map(|p| (value(t, p, e), p))
        .filter(|x| x.0 >= 450)
        .max()
}
fn defensive(t: &Turn, k: Kind, e: Effect, plan: &Plan) -> Option<(i64, Cell)> {
    let w = t.w;
    if k == Kind::Iron {
        return w
            .units
            .iter()
            .filter(|u| crate::economy::TANK.contains(&u.code))
            .take(64)
            .filter_map(|u| {
                let p = u.pos;
                let safe = e.radius + 1;
                if !t.map.in_playfield(p)
                    || !allied_clear(t, p, safe)
                    || !commitments_clear(t, plan, p, safe)
                    || w.units
                        .iter()
                        .any(|o| o.category == "infantry" && o.pos.d(p) <= safe * safe)
                    || w.targets.values().any(|o| o.pos.d(p) <= safe * safe)
                    || !t
                        .intel
                        .targets
                        .iter()
                        .any(|a| a.enemy && a.center().d(p) <= 64 && a.stats.primary.base > 0)
                {
                    return None;
                }
                let fleet = w
                    .units
                    .iter()
                    .filter(|v| {
                        crate::economy::TANK.contains(&v.code)
                            && v.pos.d(p) <= 2
                            && v.hp.is_some_and(|h| h >= 25)
                    })
                    .map(|v| i64::from(t.book.profile(*v).price.clamp(0, 100000)))
                    .sum::<i64>();
                (fleet >= 1400).then_some((fleet, p))
            })
            .max();
    }
    if k != Kind::Shield || w.surplus.is_none_or(|p| p <= 0) {
        return None;
    }
    w.bases
        .iter()
        .filter(|b| matches!(t.book.kind(b.code), TypeKind::ConYard | TypeKind::Factory))
        .filter_map(|b| {
            let p = b.pos;
            if !matches!(b.hp, Some(1..=35))
                || plan.iter().any(|(_, i)| {
                    matches!(i,Intent::Offered(a) if text(a,"unit")==b.id &&
                    matches!(text(a,"kind"),"undeploy"|"sell"))
                })
                || !t.map.visible(p)
                || !t.map.in_playfield(p)
                || !t.book.known(b.code)
                || !allied_clear(t, p, e.radius)
                || !t.intel.targets.iter().any(|a| {
                    a.enemy && a.center().d(p) <= 49 && a.stats.hit(&t.book.profile(*b)).damage > 0
                })
            {
                return None;
            }
            let saved = w
                .bases
                .iter()
                .filter(|o| o.pos.d(p) <= e.radius * e.radius)
                .map(|o| i64::from(t.book.profile(*o).price.clamp(0, 100000)))
                .sum::<i64>();
            let penalty = i64::from(e.blackout)
                * i64::try_from(
                    w.bases
                        .iter()
                        .filter(|o| t.book.profile(**o).powered)
                        .count()
                        + 1,
                )
                .ok()?
                / 2;
            (saved - penalty >= 1200).then_some((saved - penalty, p))
        })
        .max()
}

fn task_free(u: crate::world::Object, out: &Plan) -> bool {
    !out.iter().any(|(_, x)| match x {
        Intent::Offered(a) => text(a, "unit") == u.id || text(a, "target") == u.id,
        Intent::Route(o, ..) | Intent::Stance(o, ..) | Intent::Shell(o, _) => o.id == u.id,
        Intent::Interact(o, _, target) => o.id == u.id || target.id == u.id,
        Intent::Drop(..) => false,
    })
}

impl Support {
    fn warning<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let mut near = false;
        let mut current = BTreeMap::new();
        for row in list(w.view, "enemySuperweaponTimers").iter().take(128) {
            let code = text(row, "type");
            let owner = text(row, "player");
            let Some(kind @ (Kind::Nuke | Kind::Storm | Kind::Mind)) = Kind::parse(code) else {
                continue;
            };
            let Some(seconds @ 0..=20) = num(row, "displaySecondsRemaining") else {
                continue;
            };
            if owner.is_empty()
                || owner.len() > 96
                || !t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.stats.building
                        && text(e.object.raw, "owner") == owner
                        && t.book.supports(e.object.code, code)
                })
            {
                continue;
            }
            let key = (kind, owner.to_owned());
            near |= seconds <= 6
                && self.timers.get(&key).is_some_and(|&(at, last)| {
                    w.frame > at && w.frame - at <= 48 && last > seconds && last - seconds <= 4
                });
            current.insert(key, (w.frame, seconds));
        }
        self.timers = current;
        if !near || w.frame < self.spread_until || w.limit == 0 {
            return;
        }
        tasks.events.push("support_timer_warning");
        let Some(yard) = w
            .bases
            .iter()
            .find(|o| t.book.kind(o.code) == TypeKind::ConYard)
        else {
            return;
        };
        if t.intel
            .targets
            .iter()
            .any(|e| e.enemy && e.center().d(yard.pos) <= 144)
        {
            return;
        }
        let cluster = |p: Cell| {
            w.units
                .iter()
                .filter(|u| crate::economy::TANK.contains(&u.code) && u.pos.d(p) <= 16)
                .count()
        };
        if cluster(yard.pos) < 3 {
            return;
        }
        for (&id, &u) in &t.ids.units {
            if !crate::economy::TANK.contains(&u.code)
                || !matches!(u.hp, Some(60..=100))
                || tasks.occupied.contains(&id)
                || tasks.riders.contains_key(&id)
                || !task_free(u, out)
                || u.pos.d(yard.pos) > 16
            {
                continue;
            }
            if let Some((p, a)) = w
                .actions(u)
                .filter(|a| text(a, "kind") == "move")
                .take(24)
                .filter_map(|a| Cell::at(a).map(|p| (p, a)))
                .find(|&(p, _)| {
                    p.d(yard.pos) > 25
                        && p.d(u.pos) <= 25
                        && t.map.visible(p)
                        && t.map.walk(p)
                        && cluster(p) <= 1
                        && !t.intel.knowledge.avoid(u.pos, p)
                        && !w.targets.values().any(|o| o.pos.d(p) <= 64)
                        && !w.bases.iter().chain(&w.units).any(|o| o.pos == p)
                })
            {
                self.scatter = Some((id, w.frame, p));
                tasks.occupied.insert(id);
                tasks.opportunities += 1;
                tasks.events.push("support_spread_claim");
                out.push((192, Intent::Offered(a)));
                break;
            }
        }
    }
    fn allowed(t: &Turn) -> bool {
        let w = t.w;
        w.limit > 0 && w.units.len() <= 512 && w.bases.len() <= 256 && w.targets.len() <= 512
    }

    fn available(&self, t: &Turn, item: &serde_json::Value) -> Option<(Kind, Effect)> {
        let k = Kind::parse(text(item, "type"))?;
        if text(item, "target") != "cell"
            || k != Kind::ChronoWarp && self.cooling.get(&k).is_some_and(|end| t.w.frame < *end)
        {
            return None;
        }
        Some((k, t.book.support.get(k)?))
    }

    /// Refresh the public flight evidence before classifying new arrivals.
    /// Calling this again during planning never advances a flight twice.
    pub fn observe_flight(&mut self, t: &Turn, tasks: &mut Activity) {
        let w = t.w;
        if self.observed_frame == Some(w.frame) {
            return;
        }
        if self.observed_frame.is_some_and(|last| last > w.frame) {
            *self = Self::default();
        }
        let had_cohort = self
            .observed_frame
            .and_then(|frame| self.landing(frame))
            .is_some();
        self.observed_frame = Some(w.frame);
        if self
            .conversion
            .as_ref()
            .is_some_and(|s| !s.observe(t, tasks))
        {
            self.conversion = None;
        }
        self.probe.observe(t, tasks);
        if t.map.atlas.finale.is_some()
            && crate::campaign::island::fleet_scout_enabled(t)
            && t.policy.knobs.on("recon-support")
        {
            let offers = list(w.view, "superweapons")
                .iter()
                .take(if Self::allowed(t) { 128 } else { 0 })
                .filter_map(|row| self.available(t, row));
            self.probe.share(t, tasks, offers);
        }
        if self.flight.as_mut().is_some_and(|f| !f.observe(t, tasks)) {
            self.flight = None;
        }
        let has_warp = list(w.view, "superweapons")
            .iter()
            .any(|item| text(item, "type") == "ChronoWarpSpecial");
        self.chrono.observe(w.frame, has_warp);
        if !had_cohort && self.landing(w.frame).is_some() {
            tasks.events.push("drop_cohort");
        }
    }
    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        self.observe_flight(t, tasks);
        let w = t.w;
        if self.last == Some(w.frame) {
            return;
        }
        self.last = Some(w.frame);
        self.pending = None;
        self.scatter = None;
        if !Self::allowed(t) {
            return;
        }
        let mut best = None;
        let mut score = 0;
        let mut drop_mode = None;
        let mut checked = std::collections::BTreeSet::new();
        for item in list(w.view, "superweapons").iter().take(128) {
            let code = text(item, "type");
            let Some((k, e)) = self.available(t, item) else {
                continue;
            };
            if !checked.insert(k) {
                continue;
            }
            let choice = match k {
                Kind::ChronoWarp => {
                    if !t.policy.knobs.on("chrono") {
                        continue;
                    }
                    chrono::warp_destination(&self.chrono, t, out).map(|p| (1_000_000, p))
                }
                Kind::ChronoSphere => {
                    if !t.policy.knobs.on("chrono") || !self.chrono_ready(code, k) {
                        continue;
                    }
                    chrono::choose(&mut self.chrono, t, out)
                }
                Kind::SpyPlane | Kind::Reveal => {
                    if !t.policy.knobs.on("recon-support") {
                        continue;
                    }
                    self.probe
                        .choose(t, k, e.radius)
                        .map(|p| (k.camera_score(), p))
                }
                Kind::Drop | Kind::American if t.policy.knobs.on("airdrop") => {
                    if self.flight.is_some() {
                        continue;
                    }
                    let Some((tag, p)) = airdrop::choose(t, k, tasks) else {
                        tasks.events.push("drop_defer");
                        continue;
                    };
                    if score < 200 {
                        drop_mode = Some(tag);
                    }
                    Some((200, p))
                }
                Kind::Drop | Kind::American => drop_cell(t).map(|p| (200, p)),
                Kind::Storm | Kind::Mind | Kind::Nuke => offensive(t, e, out),
                Kind::Mutation if t.policy.knobs.on("mutation") && self.conversion.is_none() => {
                    mutation::choose(t, e, out)
                }
                Kind::Mutation => None,
                Kind::Shield | Kind::Iron => defensive(t, k, e, out),
            };
            if let Some((value, p)) = choice
                && value > score
            {
                score = value;
                best = Some((code, k, p));
            }
        }
        if let Some((code, k, p)) = best {
            let (tag, priority) = match k {
                Kind::ChronoWarp => ("chrono_warp_claim", 245),
                Kind::ChronoSphere => ("chrono_sphere_claim", 238),
                Kind::Drop | Kind::American => ("drop_claim", 233),
                Kind::SpyPlane | Kind::Reveal => ("recon_claim", 212),
                Kind::Storm | Kind::Mind | Kind::Nuke => ("support_attack_claim", 236),
                Kind::Mutation => ("mutation_claim", 236),
                _ => ("support_protect_claim", 238),
            };
            tasks.opportunities += 1;
            tasks.events.push(tag);
            if matches!(k, Kind::Drop | Kind::American)
                && let Some(mode) = drop_mode
            {
                tasks.events.push(mode);
            }
            out.push((priority, Intent::Drop(code, p)));
            self.pending = Some((w.frame, k, p));
        }
        self.warning(t, tasks, out);
    }
    /// Bounded provenance hint after a matching order and public aircraft observation.
    /// The tuple never proves that any particular infantryman came from this flight.
    pub fn landing(&self, frame: u32) -> Option<(Cell, u32, u32, &'static str)> {
        self.flight.as_ref()?.window(frame)
    }
    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        if let Some((id, frame, p)) = self.scatter.take()
            && frame == t.w.frame
            && let Some(u) = t.ids.get(id)
            && t.w.actions(u).any(|a| {
                text(a, "kind") == "move"
                    && Cell::at(a) == Some(p)
                    && orders.iter().any(|o| o == text(a, "id"))
            })
        {
            self.spread_until = frame.saturating_add(160);
        }
        let Some((frame, k, p)) = self.pending.take() else {
            return;
        };
        if frame == t.w.frame
            && orders.iter().any(|s| {
                let mut fields = s.split(':');
                fields.next() == Some("r")
                    && fields.next().and_then(|v| v.parse().ok()) == Some(t.w.tick)
                    && fields.next() == Some("superweapon")
                    && fields.next().and_then(Kind::parse) == Some(k)
                    && fields.next().and_then(|v| v.parse().ok()) == Some(p.0)
                    && fields.next().and_then(|v| v.parse().ok()) == Some(p.1)
                    && fields.next().is_none()
            })
        {
            if k == Kind::ChronoSphere {
                self.chrono.confirm_sphere(frame);
            } else if k == Kind::ChronoWarp {
                self.chrono.confirm_warp();
            }
            if k != Kind::ChronoWarp {
                self.cooling.insert(k, frame.saturating_add(240));
            }
            if k == Kind::Mutation
                && let Some(e) = t.book.support.get(k)
            {
                self.conversion = Some(mutation::Watch::start(t, p, e.radius));
            }
            if matches!(k, Kind::SpyPlane | Kind::Reveal)
                && let Some(e) = t.book.support.get(k)
            {
                self.probe = recon::Probe::start(t, k, p, e.radius);
            }
            if matches!(k, Kind::Drop | Kind::American) && t.policy.knobs.on("airdrop") {
                self.flight = airdrop::Flight::launch(t, k, p);
            }
        }
    }
}
