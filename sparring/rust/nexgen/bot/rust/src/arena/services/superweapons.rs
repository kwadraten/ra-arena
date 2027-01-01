//! Adapted from superweapon_controller.hpp and genetic_mutator.hpp.
//! Avoid private engine health, shroud, timers and shot schedules. A charge
//! timer permits preparation only; Io insists on a current launch grant.
use super::*;
use crate::special::Super;
use std::collections::BTreeSet;

const NUKE: u32 = 1;
const STORM: u32 = 2;
const IRON: u32 = 3;
const PARA: u32 = 4;
const DOMINATOR: u32 = 5;
const RECON: u32 = 6;
const SHIELD: u32 = 7;
const GENETIC: u32 = 8;
const CHRONO: u32 = 9;
const WARP: u32 = 10;

fn head<'a>(r: &'a Ini, k: u32) -> &'a str {
    let id = match k {
        NUKE => get(r, "SpecialWeapons", "NukeWarhead"),
        STORM => get(r, "General", "LightningWarhead"),
        DOMINATOR => get(r, "General", "DominatorWarhead"),
        GENETIC => get(r, "SpecialWeapons", "MutateExplosionWarhead"),
        _ => "",
    };
    if r.contains_key(id) {
        return id;
    }
    r.keys()
        .find(|s| s.eq_ignore_ascii_case(id))
        .map_or("", String::as_str)
}
pub(in crate::arena) fn grants(r: &Ini, cfg: &Ini) -> HashMap<String, (u32, f64)> {
    let mut table = HashMap::new();
    if !enabled(cfg, "Settings", "Enabled", false) {
        return table;
    }
    for (name, key) in cfg.get("Groups").into_iter().flatten() {
        let range = || scalar(r, name, "Range", 5.);
        let (kind, radius) = match key.as_str() {
            "MajorSP" if name == "LightningStormSpecial" => {
                (STORM, scalar(r, "General", "LightningCellSpread", 0.))
            }
            "MajorSP" => (NUKE, scalar(r, head(r, NUKE), "CellSpread", 10.)),
            "IroCurtainSP" => (IRON, range()),
            "ParaSP" => (PARA, range()),
            "PsychicDominatorSP" => (
                DOMINATOR,
                scalar(r, "General", "DominatorCaptureRange", 0.).max(scalar(
                    r,
                    head(r, DOMINATOR),
                    "CellSpread",
                    0.,
                )),
            ),
            "SpyPlaneSP" => (RECON, range()),
            "ForceShieldSP" => (SHIELD, scalar(r, "General", "ForceShieldRadius", 0.)),
            "GeneticConverterSP" => (
                GENETIC,
                if enabled(r, "General", "MutateExplosion", false) {
                    scalar(r, head(r, GENETIC), "CellSpread", 1.5)
                } else {
                    1.5
                },
            ),
            "ChronoSphereSP" => {
                table.insert("ChronoWarpSpecial".into(), (WARP, range()));
                (CHRONO, range())
            }
            _ => continue,
        };
        if (0.0..=64.).contains(&radius) {
            table.insert(name.clone(), (kind, radius));
        }
    }
    table
}
fn centers(units: &[&Object], r: f64, t: &Terrain) -> BTreeSet<Pos> {
    let mut sites = BTreeSet::new();
    let n = (r.ceil() as i32).min(32);
    for o in units {
        let (x, y) = at(o);
        for dx in -n..=n {
            for dy in -n..=n {
                let point = (x + dx, y + dy);
                if (dx * dx + dy * dy) as f64 <= r * r + 1. && t.playable(point) {
                    sites.insert(point);
                }
            }
        }
    }
    sites
}
fn stencil(p: Pos, q: Pos, w: i32, h: i32) -> bool {
    q.0 <= p.0 + 1 && q.0 + w - 1 >= p.0 - 1 && q.1 <= p.1 + 1 && q.1 + h - 1 >= p.1 - 1
}
fn size(c: &Catalog, u: &Object) -> Pos {
    c.shapes
        .get(&u.pointer_technotypeclass)
        .map_or((1, 1), |s| (s.w, s.h))
}
fn building_gap(c: &Catalog, u: &Object, p: Pos) -> f64 {
    let (x, y) = at(u);
    let (w, h) = size(c, u);
    (0.max(x - p.0).max(p.0 - x - w + 1) as f64).hypot(0.max(y - p.1).max(p.1 - y - h + 1) as f64)
}
fn worth(c: &Catalog, u: &Object) -> f64 {
    c.template(u.pointer_technotypeclass)
        .map_or(0., |t| t.cost as f64)
}
fn armor_scale(value: &str) -> f64 {
    let s = value.trim();
    let ratio = if let Some(n) = s.strip_suffix('%') {
        n.parse::<f64>().unwrap_or(0.) / 100.
    } else {
        s.parse().unwrap_or(0.)
    };
    if ratio.is_finite() {
        ratio.clamp(0., 100.)
    } else {
        0.
    }
}
struct Payload {
    raw: f64,
    spread: f64,
    end: f64,
    verses: Vec<f64>,
    capture: f64,
    bolts: f64,
    scatter: f64,
}
impl Payload {
    fn new(r: &Ini, q: Super) -> Self {
        let wh = head(r, q.kind);
        let raw = match q.kind {
            STORM => scalar(r, "General", "LightningDamage", 0.),
            DOMINATOR => scalar(r, "General", "DominatorDamage", 0.),
            NUKE => scalar(r, "NukePayload", "Damage", 0.),
            _ => 0.,
        };
        let duration = scalar(r, "General", "LightningStormDuration", 0.);
        let spread = if q.kind == STORM {
            q.radius.max(1.)
        } else {
            scalar(r, wh, "CellSpread", 0.)
        };
        Self {
            raw,
            spread,
            end: scalar(r, wh, "PercentAtMax", 1.),
            capture: scalar(r, "General", "DominatorCaptureRange", 0.),
            verses: get(r, wh, "Verses").split(',').map(armor_scale).collect(),
            bolts: duration / scalar(r, "General", "LightningHitDelay", 1.).max(1.),
            scatter: duration
                / scalar(r, "General", "LightningScatterDelay", 1.).max(1.)
                / (std::f64::consts::PI * spread.max(1.).powi(2)),
        }
    }
    fn hit(&self, kind: u32, d: f64, armor: usize) -> f64 {
        if d > self.spread {
            return 0.;
        }
        let base = self.raw * self.verses.get(armor).copied().unwrap_or(0.);
        if kind == STORM {
            return base * (if d < 0.75 { self.bolts } else { 0. } + self.scatter);
        }
        base * (1. + (self.end - 1.) * d / self.spread.max(0.01)).max(0.)
    }
}

#[derive(Default)]
pub(super) struct Weapons {
    iron: Option<(u32, Pos, u32)>,
    warp: Option<(Pos, u32)>,
    protection: Option<(Pos, f64, u32)>,
    attempt: Option<(Pos, f64, u32, i32, usize, u32)>,
}
impl Weapons {
    pub(super) fn receipt(&mut self, r: &Receipt) {
        let q = r.order;
        if q.op == 9 && q.kind == 2 {
            self.warp = r
                .accepted()
                .then_some(((q.z & 65535, q.z >> 16), r.frame.saturating_add(300)));
        }
    }
    pub(super) fn observe(&mut self, s: &Scene) {
        let f = s.io.frame;
        if let Some((stage, goal)) = s.io.iron {
            self.iron = Some((stage, goal, f.saturating_add(300)))
        }
        if let Some((p, r, expiry, tick, index, at)) = self.attempt {
            let receipt = array(s.io.d, "orderResults")
                .iter()
                .find(|row| row["tick"] == tick && row["index"] == index);
            if let Some(row) = receipt {
                if row["status"] == "admitted" && row["event"] != "OrderRefused" {
                    self.protection = Some((p, r, expiry));
                }
                self.attempt = None;
            } else if f.saturating_sub(at) > 96 {
                self.attempt = None
            }
        }
    }
    pub(super) fn protected(&self, p: Pos, f: u32) -> bool {
        self.protection
            .is_some_and(|(at, r, until)| f < until && dist(at, p) as f64 <= r * r)
    }
    fn grant(s: &Scene, kind: u32) -> Option<Super> {
        s.io.c
            .utilities(s.io.d)
            .map(|(_, q)| q)
            .find(|q| q.kind == kind)
    }
    pub(super) fn protect(&mut self, s: &mut Scene, b: &Object) -> bool {
        if self.protected(at(b), s.io.frame) {
            return true;
        }
        if !listed(
            &s.w.cfg.supers,
            "Settings",
            "ProtectionBuildings",
            s.code(b),
        ) {
            return false;
        }
        let iron = self
            .iron
            .filter(|v| v.0 == 0)
            .and_then(|_| Self::grant(s, IRON));
        let Some(q) = iron.or_else(|| Self::grant(s, SHIELD)) else {
            return false;
        };
        let cover = |p: Pos, o: &Object| {
            if q.kind == IRON {
                let (w, h) = size(s.io.c, o);
                stencil(p, at(o), w, h)
            } else {
                dist(p, at(o)) as f64 <= q.radius.powi(2)
            }
        };
        let mut best = None;
        for p in centers(&[b], q.radius, s.io.terrain) {
            if !cover(p, b) || q.kind == SHIELD && !s.io.terrain.live.contains(&p) {
                continue;
            }
            let value =
                s.gs.objects
                    .iter()
                    .filter(|u| u.object_type == 6 && s.self_unit(u) && cover(p, u))
                    .map(|u| worth(s.io.c, u))
                    .sum::<f64>();
            if best.is_none_or(|(v, _)| value > v) {
                best = Some((value, p))
            }
        }
        let Some((_, p)) = best else { return false };
        let index = s.io.orders.len();
        if !s.ability(q.index, p, "NXSP:emergency protection") {
            return false;
        }
        let cfg = &s.w.cfg.rules;
        let duration = if q.kind == IRON {
            number(cfg, "CombatDamage", "IronCurtainDuration", 0)
        } else {
            number(cfg, "General", "ForceShieldDuration", 0)
        };
        self.attempt = Some((
            p,
            q.radius,
            s.io.frame + duration.clamp(0, 60000) as u32,
            s.io.tick,
            index,
            s.io.frame,
        ));
        true
    }
    fn iron_goal(&self, s: &Scene, q: Super) -> Option<Pos> {
        let (stage, goal, until) = self.iron?;
        if stage != 0 {
            return (stage == 2 && s.io.frame <= until).then_some(goal);
        }
        let r = &s.w.cfg.rules;
        let targets =
            s.gs.objects
                .iter()
                .filter(|o| {
                    if !s.self_unit(o) || o.object_type != 1 || o.is_harvester || o.airborne {
                        return false;
                    }
                    let id = s.code(o);
                    if yes(get(r, id, "Organic"))
                        || yes(get(r, id, "BalloonHover"))
                        || !get(r, id, "Enslaves").is_empty()
                        || get(r, id, "Primary").is_empty()
                        || yes(get(r, get(r, id, "DeploysInto"), "ConstructionYard"))
                    {
                        return false;
                    }
                    s.gs.objects.iter().any(|e| {
                        s.enemy(e)
                            && dist(at(e), at(o)) < 64 * 64
                            && s.w.arena_attack(e, o).is_some_and(|(range, _)| {
                                range > 0. && (dist(at(e), at(o)) as f64).sqrt() <= range + 2.
                            })
                    })
                })
                .collect::<Vec<_>>();
        let limit = number(&s.w.cfg.supers, "Settings", "IronMinimumValue", 1800) as f64;
        let mut best = None;
        for p in centers(&targets, q.radius, s.io.terrain) {
            let mut count = 0;
            let mut value = 0.;
            for &u in &targets {
                if stencil(p, at(u), 1, 1) {
                    value += worth(s.io.c, u);
                    count += 1;
                }
            }
            if value >= limit && best.is_none_or(|(old, _)| (count, value) > old) {
                best = Some(((count, value), p));
            }
        }
        best.map(|(_, p)| p)
    }
    fn major(s: &Scene, q: Super) -> Option<Pos> {
        let targets =
            s.gs.objects
                .iter()
                .filter(|u| s.enemy(u) && (u.object_type == 6 || q.kind == DOMINATOR))
                .collect::<Vec<_>>();
        let payload = Payload::new(&s.w.cfg.rules, q);
        let mut best = None;
        for p in centers(&targets, q.radius, s.io.terrain) {
            let mut value = 0.;
            let mut secondary = 0.;
            for &u in &targets {
                let Some(t) = s.io.c.template(u.pointer_technotypeclass) else {
                    continue;
                };
                let gap = building_gap(s.io.c, u, p);
                if u.object_type == 6 {
                    let hit = payload.hit(q.kind, gap, t.armor_type as usize);
                    if hit >= u.health as f64 {
                        value += t.cost as f64;
                    }
                    secondary += hit.min(u.health as f64);
                } else if q.kind == DOMINATOR && gap <= payload.capture && !u.immune_psionics {
                    value += 1.5 * t.cost as f64
                }
            }
            if best.is_none_or(|(prior, _)| (value, secondary) > prior) {
                best = Some(((value, secondary), p));
            }
        }
        best.map(|(_, p)| p)
    }
    fn mutate(s: &Scene, q: Super) -> Option<Pos> {
        let r = &s.w.cfg.rules;
        // No enemy mutation products can be attributed to an exact event on this
        // protocol. Preserve the counter-mutation reservation while its device is seen.
        if s.gs.objects.iter().any(|o| {
            s.enemy(o)
                && o.object_type == 6
                && ["SuperWeapon", "SuperWeapon2"]
                    .iter()
                    .any(|key| get(r, s.code(o), key) == "GeneticConverterSpecial")
        }) {
            return None;
        }
        let vats =
            s.gs.objects
                .iter()
                .filter(|u| u.on_map && u.object_type == 6 && yes(get(r, s.code(u), "Cloning")))
                .map(|o| o.pointer_house)
                .collect::<HashSet<_>>();
        let brute = scalar(r, "BRUTE", "Cost", 0.);
        let men =
            s.gs.objects
                .iter()
                .filter(|u| u.object_type == 15 && (s.self_unit(u) || s.enemy(u)))
                .collect::<Vec<_>>();
        let mut scores = BTreeMap::new();
        for &o in &men {
            let loss = worth(s.io.c, o)
                * if vats.contains(&o.pointer_house) {
                    0.5
                } else {
                    1.
                };
            let reward = (if s.enemy(o) { loss } else { -loss }) + 0.5 * brute;
            for p in centers(&[o], q.radius, s.io.terrain) {
                if dist(p, at(o)) as f64 <= q.radius.powi(2) {
                    *scores.entry(p).or_insert(0.) += reward;
                }
            }
        }
        let mut best = None;
        for (&p, &value) in &scores {
            if value >= 0. && best.is_none_or(|(v, _)| value > v) {
                best = Some((value, p));
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
        let b =
            s.gs.objects
                .iter()
                .find(|o| o.object_type == 6 && s.self_unit(o))?;
        let (x, y) = at(b);
        for n in 0..=32 {
            for dx in -n..=n {
                for dy in -n..=n {
                    let p = (x + dx, y + dy);
                    if !scores.contains_key(&p) && s.io.terrain.playable(p) {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
    pub(super) fn fire(&mut self, s: &mut Scene) {
        if let Some((dest, until)) = self.warp {
            if s.io.frame > until {
                self.warp = None
            } else if let Some(q) = Self::grant(s, WARP) {
                if s.ability(q.index, dest, "NXSP:chrono destination") {
                    self.warp = None;
                }
                return;
            }
        }
        if s.io.orders.iter().any(|q| q.op == 9) {
            return;
        }
        for kind in [IRON, NUKE, STORM, DOMINATOR, GENETIC] {
            let Some(q) = Self::grant(s, kind) else {
                continue;
            };
            let (goal, reason) = match q.kind {
                IRON => (self.iron_goal(s, q), "NXSP:iron"),
                GENETIC => (Self::mutate(s, q), "NXSP:genetic"),
                _ => (Self::major(s, q), "NXSP:strategic"),
            };
            if goal.is_some_and(|p| s.ability(q.index, p, reason)) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iron_stencil_includes_diagonals_and_footprints() {
        assert!(stencil((4, 4), (5, 5), 1, 1));
        assert!(stencil((4, 4), (1, 1), 3, 3));
        assert!(!stencil((4, 4), (6, 5), 1, 1));
    }
    #[test]
    fn actual_settings_disable_grants_and_obey_case() {
        let mut r = Ini::new();
        let mut cfg = Ini::new();
        cfg.entry("Groups".into())
            .or_default()
            .insert("NukeSpecial".into(), "MajorSP".into());
        r.entry("SpecialWeapons".into())
            .or_default()
            .insert("NukeWarhead".into(), "Nuke".into());
        r.entry("NUKE".into())
            .or_default()
            .insert("CellSpread".into(), "7".into());
        assert!(grants(&r, &cfg).is_empty());
        cfg.entry("Settings".into())
            .or_default()
            .insert("Enabled".into(), "yes".into());
        assert_eq!(grants(&r, &cfg)["NukeSpecial"], (1, 7.));
        assert_eq!(armor_scale("60%"), 0.6);
    }
}
