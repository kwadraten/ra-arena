//! Production forms and per-worker clocks for a self-contained mobile mine.
use super::*;

pub(super) struct Crew {
    unit: String,
    count: i32,
    reload: i32,
    harvest: i32,
}

impl Crew {
    pub(super) fn read(s: &Section, ini: &Ini) -> Option<Self> {
        let name = field(s, "Enslaves");
        let worker = ini.get(name)?;
        let count = value(s, "SlavesNumber", 0);
        let reload = value(s, "SlaveReloadRate", 0);
        let harvest = value(worker, "HarvestRate", 1);
        (yes(worker, "Slaved", false)
            && (1..=32).contains(&count)
            && (1..=9000).contains(&reload)
            && (1..=9000).contains(&harvest))
        .then(|| Self {
            unit: name.to_owned(),
            count,
            reload,
            harvest,
        })
    }
}

#[derive(Default)]
pub struct MineRules {
    pub convertible: bool,
    pub alternate: bool,
    pub work_radius: i32,
    pub short_scan: i32,
    pub long_scan: i32,
    pub wake_delay: u32,
}

impl MineRules {
    pub(super) fn read(ini: &Ini, g: &Section, book: &Book) -> Self {
        let convertible = book.known("YAREFN")
            && book.known("SMIN")
            && book.mine_crew("YAREFN").is_some()
            && book.mine_crew("SMIN") == book.mine_crew("YAREFN")
            && ini
                .get("SMIN")
                .is_some_and(|m| field(m, "DeploysInto") == "YAREFN")
            && ini
                .get("YAREFN")
                .is_some_and(|m| field(m, "UndeploysInto") == "SMIN");
        let radius = |k, default| fixed(g, k, 256, default).clamp(0, 256 * 128) / 256;
        Self {
            convertible,
            alternate: convertible && has(g, "PrerequisiteProcAlternate", "SMIN"),
            work_radius: radius("SlaveMinerSlaveScan", 0x1000),
            short_scan: radius("SlaveMinerShortScan", 0x500),
            long_scan: radius("SlaveMinerLongScan", 0),
            wake_delay: value(g, "SlaveMinerKickFrameDelay", 0).clamp(0, 9000) as u32,
        }
    }
}

impl Book {
    pub fn mine_crew(&self, code: &str) -> Option<(&str, i32, i32, i32)> {
        let c = self.crews.get(code)?;
        self.known(&c.unit)
            .then_some((&c.unit, c.count, c.reload, c.harvest))
    }

    /// One full load per worker. Walking and harvest overlap across workers.
    /// The first cut, ramp positioning and escort delays still require calibration.
    pub fn mine_cycle(&self, distance: i32) -> Option<(i32, i32)> {
        let (worker, count, reload, harvest) = self.mine_crew("YAREFN")?;
        let s = self.get(worker, "infantry", 0, None);
        if s.speed <= 0
            || !(1..=100).contains(&s.storage)
            || self.mines.work_radius == 0
            || distance < 0
            || distance > self.mines.work_radius
        {
            return None;
        }
        let road = distance.max(1) * 256 / s.speed;
        Some((s.storage * count, s.storage * harvest + 2 * road + reload))
    }
}
