//! Bounded, early field damage from the rules active on this map.
//! A pulse is a planning estimate. Exact movement and the next engine phase are unknown.
use super::*;

pub(crate) struct Radiation {
    max: i32,
    delay: i32,
    decay: i32,
    duration: i32,
    factor: i32,
    verses: [i32; 11],
}

impl Radiation {
    pub(super) fn read(ini: &Ini) -> Option<Self> {
        let s = ini.get("Radiation")?;
        let wh = ini.get(field(s, "RadSiteWarhead"))?;
        if !yes(wh, "Radiation", false) {
            return None;
        }
        let positive = |key: &str| {
            s.get(key)?
                .parse::<i32>()
                .ok()
                .filter(|v| (1..=100_000).contains(v))
        };
        let factor = fixed(s, "RadLevelFactor", 1000, 0);
        if !(1..=10000).contains(&factor) {
            return None;
        }
        let mut parts = field(wh, "Verses").split(',');
        let mut verses = [0; 11];
        for v in &mut verses {
            let coefficient = real(parts.next()?)?;
            if !(0.0..=10.0).contains(&coefficient) {
                return None;
            }
            *v = (1000. * coefficient).round() as i32;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            max: positive("RadLevelMax")?,
            delay: positive("RadApplicationDelay")?,
            decay: positive("RadLevelDelay")?,
            duration: positive("RadDurationMultiple")?,
            factor,
            verses,
        })
    }

    pub(crate) fn persistence(&self, slot: Slot) -> u32 {
        slot.rad_level
            .min(self.max)
            .saturating_mul(self.duration)
            .clamp(0, 3600) as u32
    }

    /// Count only full intervals before the first decay or 48 frames.
    /// The initial burst uses a different armor table and is not credited here.
    pub fn exposure(&self, slot: Slot, target: &Stats, distance_squared: i32) -> i32 {
        if !slot.radiates()
            || target.rad_immune()
            || target.air
            || target.building
            || distance_squared < 0
        {
            return 0;
        }
        let level = slot.rad_level.min(self.max);
        let window = level
            .saturating_mul(self.duration)
            .min(self.decay)
            .clamp(0, 48);
        let pulses = window / self.delay;
        if pulses == 0 {
            return 0;
        }
        let spread = slot.radius / 256;
        let radius = spread * 256 + 128;
        let distance = (i64::from(distance_squared) * 256 * 256).isqrt();
        if spread <= 0 || distance >= i64::from(radius) {
            return 0;
        }
        let remaining =
            (i64::from(level) * (i64::from(radius) - distance) / i64::from(radius)) as i32;
        let factor = self.verses.get(target.armor).copied().unwrap_or_default();
        scaled(scaled(remaining, self.factor), factor) * pulses
    }
}

impl Slot {
    pub fn radiates(self) -> bool {
        self.rad_level > 0 && self.flags & RAD != 0
    }
}

impl Stats {
    /// Requires a working deploy weapon with a positive field radius.
    pub fn deploys_radiation(&self) -> bool {
        self.deployer && self.deploy_fire && self.deployed.radiates() && self.deployed.radius > 0
    }

    pub fn rad_immune(&self) -> bool {
        self.immune & RAD != 0
    }
}
