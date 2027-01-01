//! Representative stationary enemy at its normal layer. A visible observation
//! may override air/naval; no inference of lock, links, bridge or ammunition.
use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Selection {
    pub infantry: bool,
    pub repairable: bool,
    pub radar: bool,
    pub spy_special: bool,
    pub harvester: bool,
    pub delay: i32,
    pub submerged: bool,
    pub hover: bool,
    pub drainable: bool,
    pub strikeable: bool,
    pub land: i8,
    pub sea: i8,
    pub gattling: bool,
    pub fixed: bool,
    pub open: bool,
    pub transport_slot: i8,
}
impl Selection {
    pub(super) fn parse(s: &Section, building: bool) -> Self {
        Self {
            repairable: building && yes(s, "EngineerRepairable", yes(s, "Repairable", true)),
            radar: yes(s, "Radar", false),
            harvester: yes(s, "Harvester", false),
            submerged: yes(s, "Underwater", false),
            hover: field(s, "SpeedType").eq_ignore_ascii_case("Hover"),
            drainable: yes(s, "Drainable", false),
            strikeable: building
                && yes(s, "CanC4", true)
                && !(yes(s, "ResourceDestination", false) && yes(s, "ResourceGatherer", false)),
            land: value(s, "LandTargeting", 0).clamp(-1, 3) as i8,
            sea: value(s, "NavalTargeting", 0).clamp(-1, 8) as i8,
            gattling: yes(s, "IsGattling", false),
            fixed: value(s, "TurretCount", 0) > 0,
            open: yes(s, "OpenTopped", false),
            transport_slot: value(s, "OpenTransportWeapon", -1).clamp(-1, 2) as i8,
            ..Default::default()
        }
    }
}

impl Stats {
    /// Radar infiltration takes precedence over money, technology and power effects.
    pub fn spy_site(self) -> bool {
        self.spyable && !self.mode.radar
    }
    pub fn infantry(&self) -> bool {
        self.mode.infantry
    }
    pub fn gattling(&self) -> bool {
        self.mode.gattling
    }
    pub fn strikeable(&self) -> bool {
        self.mode.strikeable
    }
    pub fn drainable(&self) -> bool {
        self.mode.drainable
    }
    pub fn immune_to_control(&self) -> bool {
        self.immune & CONTROL != 0
    }
    pub fn immune_to_parasite(&self) -> bool {
        self.immune & DRONE != 0
    }

    fn choose(&self, d: &Stats, water: bool) -> Slot {
        let (p, q) = (self.primary, self.secondary);
        let m = &self.mode;
        if m.gattling {
            return if d.air { q } else { p };
        }
        if m.fixed
            || q.unused
            || (!q.air && !q.ground && !q.spawner)
            || (!p.air && !p.ground && !p.spawner)
        {
            return p;
        }
        if q.status == Status::Strike {
            return if d.mode.strikeable { q } else { p };
        }
        if q.status == Status::Drain {
            return if d.mode.drainable { q } else { p };
        }
        if p.status == Status::Lift && d.building {
            return q;
        }
        let nonzero = |gun: Slot| gun.verses.get(d.armor).is_some_and(|v| *v > 0);
        if !nonzero(q) {
            return p;
        }
        if !nonzero(p) {
            return q;
        }
        let secondary = if water {
            match m.sea {
                1 => d.mode.submerged,
                3 => d.organic,
                4 => !d.mode.hover && !d.organic,
                _ => false,
            }
        } else if d.air {
            q.air
        } else {
            m.land == 2
        };
        if secondary { q } else { p }
    }

    /// Static candidate only. Never fall through to the other slot on immunity.
    pub fn selected(&self, d: &Stats) -> Option<Slot> {
        let water = !d.air && (d.naval || d.mode.submerged);
        if !d.air
            && if water {
                match self.mode.sea {
                    6 => true,
                    0 => d.mode.submerged,
                    2 => !d.mode.submerged,
                    _ => false,
                }
            } else {
                self.mode.land == 1
            }
        {
            return None;
        }
        let s = self.choose(d, water);
        if s.unused
            || (if d.air {
                !s.air
            } else {
                !s.ground && !s.spawner
            })
        {
            return None;
        }
        Some(s)
    }
}
pub(super) struct Fragments([Vec<(i32, Slot)>; 2]);
impl Fragments {
    pub(super) fn parse(ini: &Ini, rookie: &str, elite: &str) -> Option<Self> {
        let paths = [rookie, elite].map(|first| {
            let mut path = Vec::new();
            let mut next = first;
            for _ in 0..2 {
                let Some(p) = ini.get(next).and_then(|s| ini.get(field(s, "Projectile"))) else {
                    break;
                };
                let count = value(p, "ShrapnelCount", 0);
                if !(1..=64).contains(&count) {
                    break;
                }
                next = field(p, "ShrapnelWeapon");
                let slot = Slot::parse(ini, next);
                if slot.effect != Effect::Damage || slot.base <= 0 || slot.range <= 0 {
                    break;
                }
                path.push((count, slot));
            }
            path
        });
        paths.iter().any(|p| !p.is_empty()).then_some(Self(paths))
    }
}

/// First tick in each stage during continuous tracking from cold. The
/// old charge is tested before each increase, with at most one promotion
/// per visit. The last threshold caps charging, not another weapon pair.
pub(super) fn stage_times(s: &Section, slots: usize) -> [Vec<u32>; 2] {
    let read = |prefix: &str| -> Option<Vec<u32>> {
        let n = field(s, "WeaponStages").parse::<usize>().ok()?;
        let rate = field(s, "RateUp").parse::<u32>().ok()?;
        if !(2..=32).contains(&n) || slots != 2 * n || !(1..=i32::MAX as u32).contains(&rate) {
            return None;
        }
        let mut times = Vec::with_capacity(n);
        let (mut threshold, mut start) = (0u32, 0u32);
        for i in 1..=n {
            let level = field(s, &format!("{prefix}{i}")).parse::<u32>().ok()?;
            if level <= threshold || level > i32::MAX as u32 - (rate - 1) {
                return None;
            }
            times.push(start);
            start = (start + 1).max(level.div_ceil(rate));
            threshold = level;
        }
        Some(times)
    };
    ["Stage", "EliteStage"].map(|prefix| read(prefix).unwrap_or_default())
}

impl Book {
    /// First two generations only. Each requires an actual eligible nearby
    /// secondary victim. Do not add these to the parent target's damage.
    pub fn fragments(&self, code: &str, veteran: u8, depth: u8) -> Option<(i32, Slot)> {
        self.fragments.get(code)?.0[usize::from(veteran == 3)]
            .get(usize::from(depth.checked_sub(1)?))
            .copied()
    }
    /// An incomplete clock at one rank cannot borrow the other rank's timing.
    pub(crate) fn stage_times(&self, code: &str, s: &Stats) -> Option<&[u32]> {
        let times = &self.entries.get(code)?.stage_times[usize::from(s.veteran == 3)];
        (!times.is_empty()).then_some(times.as_slice())
    }

    /// Stage is zero based. Missing/invalid stages cannot grant hot barrels.
    pub fn stage(&self, code: &str, mut stats: Stats, stage: u8) -> Stats {
        if stats.mode.gattling {
            let slot = |idx: usize| {
                self.entries
                    .get(code)
                    .and_then(|e| e.modes.get(2 * usize::from(stage) + idx))
                    .map_or_else(Slot::default, |s| s[usize::from(stats.veteran == 3)])
            };
            stats.primary = slot(0);
            stats.secondary = slot(1);
        }
        stats
    }

    /// One confirmed passenger, not a clone of the host or of its passengers.
    pub fn rider(&self, carrier: Stats, mut rider: Stats) -> Option<Stats> {
        if !carrier.mode.open || !carrier.may_board(&rider) {
            return None;
        }
        match rider.mode.transport_slot {
            -1 => {}
            0 => rider.secondary = Slot::default(),
            1 => {
                rider.primary = if rider.deployer {
                    rider.deployed
                } else {
                    rider.secondary
                };
                rider.secondary = Slot::default()
            }
            _ => return None,
        }
        if rider.primary.no_transport {
            rider.primary = Slot::default()
        }
        if rider.secondary.no_transport {
            rider.secondary = Slot::default()
        }
        for s in [&mut rider.primary, &mut rider.secondary] {
            if s.range > 0 {
                s.range = (s.range + self.rider_bonus).clamp(0, 128 * SCALE);
            }
        }
        rider.firepower = scaled(rider.firepower, self.rider_power);
        (rider.primary.air || rider.primary.ground).then_some(rider)
    }

    /// A boarding order confirms no rank for a rider after embarkation.
    /// Estimate one available weapon against the current threat. Range,
    /// reload and bonuses come from the same rules as combat resolution.
    pub(crate) fn fortress_rider<'a>(
        &self,
        hull: Stats,
        crew: &'a [String],
        contact: Option<(Stats, i32)>,
    ) -> Option<&'a str> {
        if !hull.fortress() {
            return None;
        }
        let score = |s: Stats| {
            if let Some((enemy, distance)) = contact {
                let h = s.hit(&enemy);
                let ready = distance > 0 && h.damage > 0 && (h.min..=h.range).contains(&distance);
                let rate = i64::from(h.damage) * i64::from(h.burst.max(1)) * 100
                    / i64::from(h.reload.max(1));
                (ready, rate, h.range)
            } else {
                s.guns(false)
                    .map(|w| {
                        (
                            false,
                            i64::from(w.base.max(0)) * 100 / i64::from(s.reload(w)),
                            w.range,
                        )
                    })
                    .max()
                    .unwrap_or_default()
            }
        };
        let base = score(hull);
        crew.iter()
            .take(hull.seats.clamp(0, 16) as usize)
            .filter_map(|code| {
                let rider = self.rider(hull, self.get(code, "infantry", 0, None))?;
                let value = score(rider);
                (value.1 > 0 && value > base).then_some((value, code.as_str()))
            })
            .max()
            .map(|(_, code)| code)
    }
}
