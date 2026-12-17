//! Seat-local hints only. No passenger list, heading, hidden contact, drop
//! success or transfer of control is inferred from a button becoming ready.
use super::{Activity, Cell, Ini, Kind, Turn};
use crate::campaign::{Country, Phase};

pub(super) fn descent(ini: &Ini) -> Option<u32> {
    let g = ini.get("General")?;
    let height: u32 = ini
        .get("PDPLANE")
        .and_then(|p| p.get("FlightLevel"))
        .filter(|v| *v != "-1")
        .or_else(|| g.get("FlightLevel"))?
        .parse()
        .ok()?;
    let cap: i32 = g.get("ParachuteMaxFallRate")?.parse().ok()?;
    if !(1..=65535).contains(&height) || !(-256..=-1).contains(&cap) {
        return None;
    }
    Some(height.div_ceil(cap.unsigned_abs()))
}

#[derive(Default)]
pub(super) struct Manifest {
    loads: [Option<Load>; 4],
    authored: bool,
}
#[derive(Clone, Copy)]
struct Load {
    code: &'static str,
    count: i32,
    speed: i32,
    radius: i32,
}
impl Manifest {
    pub(super) fn read(ini: &Ini) -> Self {
        let read = |prefix: &str| -> Option<Load> {
            let g = ini.get("General")?;
            let code = match g.get(&format!("{prefix}ParaDropInf"))?.trim() {
                "E1" => "E1",
                "E2" => "E2",
                "INIT" => "INIT",
                _ => return None,
            };
            let count = g.get(&format!("{prefix}ParaDropNum"))?.parse().ok()?;
            let radius: i32 = g.get("ParadropRadius")?.parse().ok()?;
            let speed: i32 = ini.get("PDPLANE")?.get("Speed")?.parse().ok()?;
            ((1..=24).contains(&count)
                && (1..=100).contains(&speed)
                && (256..=2048).contains(&radius))
            .then_some(Load {
                code,
                count,
                speed: (speed * 256 / 100).clamp(1, 255),
                radius: (radius + 255) / 256,
            })
        };
        Self {
            loads: ["Amer", "Ally", "Sov", "Yuri"].map(read),
            authored: ini.contains_key("PDPLANE")
                || ini
                    .get("General")
                    .is_some_and(|g| g.contains_key("ParadropRadius")),
        }
    }
    fn cargo(&self, k: Kind, c: Country) -> Option<Load> {
        self.loads[match (k, c) {
            (Kind::American, _) => 0,
            (
                Kind::Drop,
                Country::America
                | Country::Korea
                | Country::France
                | Country::Germany
                | Country::Britain,
            ) => 1,
            (Kind::Drop, Country::Russia | Country::Cuba | Country::Iraq | Country::Libya) => 2,
            (Kind::Drop, Country::Yuri) => 3,
            _ => return None,
        }]
    }
}
fn load(t: &Turn, k: Kind) -> Option<Load> {
    t.book.support.cargo.cargo(k, Country::read(t.w))
}
fn flight_frames(a: Cell, b: Cell, speed: i32) -> u32 {
    (a.d(b).isqrt() * 256 / speed).clamp(0, 2048) as u32
}

pub(super) struct Flight {
    cell: Cell,
    load: Load,
    sent: u32,
    last: u32,
    aircraft: Option<Cell>,
    near: Option<u32>,
    baseline: (usize, usize),
    cohort: bool,
}
fn population(t: &Turn, p: Cell, cargo: Load) -> (usize, usize) {
    let mut total = 0;
    let mut local = 0;
    for u in &t.w.units {
        if u.code == cargo.code {
            total += 1;
            local += usize::from(u.pos.d(p) <= (cargo.radius + 3).pow(2));
        }
    }
    (total, local)
}
impl super::Support {
    /// Configured upper bound, not a claim about surviving passengers.
    pub fn landing_count(&self, frame: u32) -> Option<usize> {
        self.landing(frame)?;
        Some(self.flight.as_ref()?.load.count as usize)
    }
}

impl Flight {
    pub(super) fn launch(t: &Turn, k: Kind, cell: Cell) -> Option<Self> {
        let load = load(t, k)?;
        if t.w.count(crate::knowledge::code_set(
            crate::knowledge::CodeSet::Paradrop,
        )) > 0
        {
            return None;
        }
        Some(Self {
            cell,
            load,
            sent: t.w.frame,
            last: t.w.frame,
            aircraft: None,
            near: None,
            baseline: population(t, cell, load),
            cohort: false,
        })
    }
    pub(super) fn window(&self, frame: u32) -> Option<(Cell, u32, u32, &'static str)> {
        if !self.cohort {
            return None;
        }
        let near = self.near?;
        let end = near.saturating_add(160);
        (frame >= self.last && frame - self.last <= 16 && frame <= end).then_some((
            self.cell,
            near,
            end,
            self.load.code,
        ))
    }
    pub(super) fn observe(&mut self, t: &Turn, tasks: &mut Activity) -> bool {
        let now = t.w.frame;
        if now <= self.last || now - self.last > 32 || now.saturating_sub(self.sent) > 2400 {
            return false;
        }
        let mut planes = t.w.units.iter().filter(|u| {
            crate::knowledge::contains_code(crate::knowledge::CodeSet::Paradrop, u.code)
        });
        if let Some(u) = planes.next() {
            if planes.next().is_some()
                || self.aircraft.is_none() && now - self.sent > 64
                || self.aircraft.is_some_and(|p| {
                    u.pos.d(p) > (3 + (now - self.last) as i32 * self.load.speed / 256).pow(2)
                })
            {
                return false;
            }
            if self.aircraft.is_none() {
                tasks.events.push("drop_aircraft");
            }
            self.aircraft = Some(u.pos);
            if self.near.is_none() && u.pos.d(self.cell) <= (self.load.radius + 2).pow(2) {
                self.near = Some(now);
                tasks.events.push("drop_overflight");
            }
        } else if self.near.is_none() && (self.aircraft.is_some() || now - self.sent >= 64) {
            return false;
        }
        self.last = now;
        let pop = population(t, self.cell, self.load);
        if let Some(near) = self.near {
            if now - near > 160 {
                return false;
            }
            if !self.cohort
                && self.load.count >= 2
                && pop.1 <= self.baseline.1 + self.load.count as usize
                && pop.0 >= self.baseline.0 + 2
                && pop.1 >= self.baseline.1 + 2
            {
                self.cohort = true;
            }
        } else {
            self.baseline = pop;
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Role {
    Raid,
    Front,
    Home,
}
impl Role {
    // Front positions age faster than fixed sites. A reserve still helps
    // after the current fight. Penalize ground-ready latency accordingly.
    fn delay_cost(self, approach: u32, descent: u32) -> i32 {
        let ready = approach.saturating_add(descent);
        let lifetime = match self {
            Self::Front => 12,
            Self::Raid => 22,
            Self::Home => 40,
        };
        (approach / 12 + ready / lifetime).min(2000) as i32
    }
    fn event(self) -> &'static str {
        match self {
            Self::Raid => "drop_raid",
            Self::Front => "drop_front",
            Self::Home => "drop_reserve",
        }
    }
}

fn neighbors(p: Cell, d: i32) -> [Cell; 4] {
    [
        Cell(p.0 + d, p.1),
        Cell(p.0 - d, p.1),
        Cell(p.0, p.1 + d),
        Cell(p.0, p.1 - d),
    ]
}
fn ground(t: &Turn, p: Cell) -> bool {
    t.map.in_playfield(p)
        && t.map.walk(p)
        && t.map.visible(p)
        && t.map.surface(p).is_some_and(|(f, _, l)| {
            f & (4 | 8 | 16 | 32) == 0 && l.is_none_or(|x| matches!(x, 0 | 1 | 5 | 7 | 9))
        })
}
fn clear(t: &Turn, p: Cell, tasks: &Activity) -> bool {
    ground(t, p)
        && neighbors(p, 1)
            .into_iter()
            .filter(|&q| ground(t, q) && t.map.can_cross(p, q))
            .count()
            >= 3
        && !tasks.deploying.iter().any(|q| q.d(p) <= 9)
        && !t.w.ores.iter().any(|(q, _)| p.d(*q) <= 2)
        && !t.w.units.iter().any(|u| p == u.pos)
        && !super::list(t.w.view, "allies")
            .iter()
            .any(|u| Cell::at(u).is_some_and(|q| p.d(q) <= 9))
        && !t.w.bases.iter().chain(t.w.targets.values()).any(|o| {
            let d = p.d(o.pos);
            if d <= 4 {
                return true;
            }
            if o.category != "building" {
                return false;
            }
            let (x, y) = t.book.profile(*o).footprint;
            (o.pos.0 - 1..=o.pos.0 + x.max(2)).contains(&p.0)
                && (o.pos.1 - 1..=o.pos.1 + y.max(2)).contains(&p.1)
        })
}
// Approximate the cost along a home-side corridor. The engine chooses an
// edge, then samples a point on that edge. Never claim to know its path.
fn corridor(a: Cell, b: Cell, e: Cell, r: i32) -> bool {
    let q = i64::from(a.d(b));
    if q == 0 {
        return a.d(e) <= r * r;
    }
    let u = (i64::from((e.0 - a.0) * (b.0 - a.0) + (e.1 - a.1) * (b.1 - a.1))).clamp(0, q);
    let d = |x: i32, y: i32, z: i32| (i64::from(x - z) * q + i64::from(y - x) * u).pow(2);
    d(a.0, b.0, e.0) + d(a.1, b.1, e.1) <= (i64::from(r) * q).pow(2)
}

struct Risk {
    pos: Cell,
    air: i32,
    ground: i32,
    crush: bool,
    spread: bool,
}
fn hazard(risks: &[Risk], p: Cell, from: Cell, load: Load) -> Option<i32> {
    let mut risk = 0;
    for r in risks {
        let d = p.d(r.pos);
        if r.air > 0 {
            if d <= (r.air + load.radius).pow(2) {
                return None;
            }
            if corridor(from, p, r.pos, r.air + 1) {
                risk += 175;
            }
        }
        if r.crush && d <= 49 || r.ground > 0 && d <= (r.ground + load.radius / 2).pow(2) {
            return None;
        }
        if r.ground > 0 && d <= (r.ground + load.radius + 4).pow(2) {
            risk += if r.spread { 95 } else { 36 };
        }
        if risk >= 300 {
            return None;
        }
    }
    Some(risk)
}

pub(super) fn choose(t: &Turn, k: Kind, tasks: &Activity) -> Option<(&'static str, Cell)> {
    let Some(load) = load(t, k) else {
        // Compatibility with profile-free, terrain-light protocol fixtures.
        if t.book.support.cargo.authored {
            return None;
        }
        return super::drop_cell(t).map(|p| ("drop_legacy", p));
    };
    let foot = t.book.get(load.code, "infantry", 0, None);
    let w = t.w;
    let dir = &t.intel.directive;
    // A fleeting contact is still a threat to local guards. It is weak
    // evidence for diverting an entire group that arrives much later.
    let mut local = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.building && e.center().d(w.home) <= 196);
    let first = local.next();
    let critical = tasks.rear_alarm.is_some()
        || matches!(dir.phase, Phase::Rebuild | Phase::Recover)
        || local.next().is_some()
        || first.is_some_and(|e| {
            if e.stats.engineer
                || e.stats.spy
                || e.stats.demolition
                || w.bases
                    .iter()
                    .any(|b| b.hp.is_some_and(|hp| hp <= 85) && b.pos.d(e.center()) <= 196)
            {
                return true;
            }
            let moving_out = t.intel.knowledge.contacts.iter().any(|c| {
                c.seen == w.frame
                    && c.cell == e.center()
                    && c.code == e.object.code
                    && c.owner == super::text(e.object.raw, "owner")
                    && c.trail.velocity.is_some_and(|v| {
                        let prev = Cell(c.cell.0 - v.0, c.cell.1 - v.1);
                        prev.d(w.home) < c.cell.d(w.home)
                    })
            });
            !moving_out && (e.center().d(w.home) <= 100 || t.book.support.descent() < 192)
        });
    let troops: Vec<_> = w
        .units
        .iter()
        .filter(|u| {
            let s = t.book.profile(**u);
            !s.aircraft
                && !s.naval
                && !s.spy
                && !s.engineer
                && s.storage == 0
                && s.primary.base > 0
                && s.primary.ground
                && u.hp.unwrap_or(100) > 35
        })
        .collect();
    let risks: Vec<_> = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy)
        .filter_map(|e| {
            let mut r = Risk {
                pos: e.center(),
                air: 0,
                ground: 0,
                crush: e.stats.crusher(),
                spread: false,
            };
            for gun in [e.stats.primary, e.stats.secondary, e.stats.deployed] {
                if gun.base <= 0 {
                    continue;
                }
                let reach = (gun.range / 256).clamp(0, 30) + 1;
                if gun.air {
                    r.air = r.air.max(reach);
                }
                if gun.ground && (foot.full == 0 || gun.damage(&foot) > 0) {
                    r.ground = r.ground.max(reach);
                    r.spread |= gun.radius > 0;
                }
            }
            (r.air > 0 || r.crush || r.ground > 0).then_some(r)
        })
        .collect();
    let count = |p: Cell| {
        troops
            .iter()
            .filter(|u| u.pos.d(p) <= 144 && u.category == "infantry")
            .count() as i32
    };
    let guarding = count(w.home);
    let mut best = None;
    let mut score = 65;
    let mut rate = |p: Cell, kind: Role, base: i32| {
        if base <= score || !clear(t, p, tasks) {
            return;
        }
        let Some(risk) = hazard(&risks, p, w.home, load) else {
            return;
        };
        // This is a relative planning cost, not a guaranteed landing time.
        let approach = flight_frames(w.home, p, load.speed) + 96;
        let delay = kind.delay_cost(approach, t.book.support.descent());
        let net = base - risk - delay - t.intel.pressure(p) * 50;
        if net > score {
            score = net;
            best = Some((kind.event(), p));
        }
    };
    let reserve = if critical {
        335
    } else if guarding < load.count {
        145
    } else {
        42
    };
    if w.rally.d(w.home) <= 144 {
        rate(w.rally, Role::Home, reserve + 4);
    }
    for p in neighbors(w.home, 6).into_iter().chain(neighbors(w.home, 9)) {
        rate(p, Role::Home, reserve);
    }
    // fronts.plan runs later. Count contacts around an actual armored group
    // rather than using an assignment from the previous decision.
    for u in troops
        .iter()
        .filter(|u| u.category == "vehicle" && u.pos.d(w.home) > 144)
        .take(10)
    {
        let escorts = troops
            .iter()
            .filter(|o| o.category == "vehicle" && o.pos.d(u.pos) <= 100)
            .count() as i32;
        let gap = (escorts + 1 - count(u.pos)).clamp(0, load.count);
        if escorts < 2 || gap == 0 {
            continue;
        }
        let pressure = t
            .intel
            .targets
            .iter()
            .any(|e| e.enemy && e.center().d(u.pos) <= 400);
        if !pressure && !matches!(dir.phase, Phase::Advance | Phase::Contain) {
            continue;
        }
        // A fixed, publicly visible objective is less likely to move
        // during the descent. Keep the landing inside the column's reach.
        if let Some(site) = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building && e.center().d(u.pos) <= 144)
            .min_by_key(|e| e.center().d(u.pos))
        {
            for p in neighbors(site.center(), load.radius.max(4)) {
                if p.d(u.pos) <= 49 {
                    rate(p, Role::Front, 247 + gap * 18 + 64);
                }
            }
        }
        for p in neighbors(u.pos, 5) {
            if p.d(w.home) > u.pos.d(w.home) + 25 {
                continue;
            }
            rate(
                p,
                Role::Front,
                247 + gap * 18 + if pressure { 40 } else { 0 },
            );
        }
    }
    if !critical && load.count >= 3 {
        let mut sites: Vec<_> = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.stats.building && e.center().d(w.home) > 324)
            .collect();
        sites.sort_by_key(|e| std::cmp::Reverse(e.priority()));
        for e in sites.into_iter().take(8) {
            let value = if e.stats.income > 0
                || e.stats.storage > 0
                || !e.stats.factory.is_empty()
                || e.stats.critical
            {
                65
            } else {
                0
            };
            let distraction = troops.iter().any(|u| u.pos.d(e.center()) <= 625);
            for p in neighbors(e.center(), load.radius + 1) {
                rate(
                    p,
                    Role::Raid,
                    185 + value + if distraction { 40 } else { 0 } + (load.count * 5).min(40),
                );
            }
        }
    }
    best
}

#[cfg(test)]
mod tests;
