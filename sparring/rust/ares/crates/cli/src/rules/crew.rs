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
    /// Deployed crew host whose crew drives the mobile mine income cycle.
    /// Discovered from the rule layers rather than a fixed stock code.
    pub host: Option<String>,
}

impl MineRules {
    pub(super) fn read(ini: &Ini, g: &Section, book: &Book) -> Self {
        // Discover a convertible mobile mine from the rule layers: a deployed
        // crew host and its undeployed vehicle must link to each other through
        // `UndeploysInto`/`DeploysInto` and carry the same valid `Enslaves`
        // crew data. Codes are visited in sorted order so the first pair is
        // deterministic and no stock code is named here.
        let mut convertible = false;
        let mut host = None;
        let mut vehicle = None;
        for code in book.entries.keys() {
            let Some(section) = ini.get(code) else {
                continue;
            };
            let unit = field(section, "UndeploysInto");
            if unit.is_empty() || !book.known(unit) {
                continue;
            }
            let linked = ini
                .get(unit)
                .is_some_and(|m| field(m, "DeploysInto") == code.as_str());
            if linked
                && book.mine_crew(code).is_some()
                && book.mine_crew(code) == book.mine_crew(unit)
            {
                convertible = true;
                host = Some(code.clone());
                vehicle = Some(unit.to_owned());
                break;
            }
        }
        if host.is_none() {
            // A lone crew host still supplies a cycle estimate when conversion
            // is unavailable. Prefer a deployable host (`UndeploysInto` set),
            // then the first crewed code in sorted order.
            host = book
                .entries
                .keys()
                .filter(|code| book.mine_crew(code).is_some())
                .find(|code| {
                    ini.get(*code)
                        .is_some_and(|s| !field(s, "UndeploysInto").is_empty())
                })
                .or_else(|| {
                    book.entries
                        .keys()
                        .find(|code| book.mine_crew(code).is_some())
                })
                .cloned();
        }
        let radius = |k, default| fixed(g, k, 256, default).clamp(0, 256 * 128) / 256;
        Self {
            convertible,
            alternate: convertible
                && vehicle
                    .as_deref()
                    .is_some_and(|u| has(g, "PrerequisiteProcAlternate", u)),
            work_radius: radius("SlaveMinerSlaveScan", 0x1000),
            short_scan: radius("SlaveMinerShortScan", 0x500),
            long_scan: radius("SlaveMinerLongScan", 0),
            wake_delay: value(g, "SlaveMinerKickFrameDelay", 0).clamp(0, 9000) as u32,
            host,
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
        let host = self.mines.host.as_deref()?;
        let (worker, count, reload, harvest) = self.mine_crew(host)?;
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

#[cfg(test)]
mod tests {
    use crate::rules::{Kind, Role, tests::compile};

    const PAIR: &str = "\
[General]
PrerequisiteProcAlternate=MB
[InfantryTypes]
9=SLAVE
[SLAVE]
Slaved=yes
Storage=3
Speed=4
HarvestRate=150
[VehicleTypes]
9=MB
[MB]
Speed=4
DeploysInto=HOST
Enslaves=SLAVE
SlavesNumber=4
SlaveReloadRate=24
[BuildingTypes]
9=HOST
[HOST]
UndeploysInto=MB
Enslaves=SLAVE
SlavesNumber=4
SlaveReloadRate=24
";

    #[test]
    fn renamed_mobile_mine_pair_is_discovered_from_rule_links() {
        let b = compile(PAIR);
        assert!(b.mines.convertible);
        assert!(b.mines.alternate);
        assert_eq!(b.mines.host.as_deref(), Some("HOST"));
        // Four workers carrying 3 bales at speed 4 (10 units/frame) over
        // 3 cells: road = 76 frames. Payload = 3 * 4; period =
        // 3 * 150 + 2 * 76 + 24 = 626.
        assert_eq!(b.mine_cycle(3), Some((12, 626)));
    }

    #[test]
    fn deployed_mine_is_a_refinery_but_not_a_hauler_dock() {
        let b = compile(&format!(
            "{PAIR}[BuildingTypes]\n10=DEPOT\n[DEPOT]\nDockUnload=yes\nNumberOfDocks=1\n\
             [HARV]\nHarvester=yes\nDock=DEPOT,HOST\n"
        ));
        assert!(b.codes_of_kind(Kind::Refinery).iter().any(|c| c == "HOST"));
        assert!(b.catalog().facts("HOST").is_economy);
        assert_eq!(b.role("MB"), Role::Miner);
        assert_ne!(b.kind("MB"), Kind::Refinery);
        assert!(b.deposits_at("HARV", "DEPOT"));
        assert!(!b.deposits_at("HARV", "HOST"));
    }

    #[test]
    fn deployment_links_without_workers_do_not_make_a_refinery() {
        let b = compile(&format!("{PAIR}[SLAVE]\nSlaved=no\n"));
        assert!(!b.mine_host("HOST"));
        assert_ne!(b.kind("HOST"), Kind::Refinery);
    }

    #[test]
    fn broken_conversion_keeps_a_cycle_host_but_disables_conversion() {
        let b = compile(&format!("{PAIR}[MB]\nDeploysInto=none"));
        assert!(!b.mines.convertible);
        assert!(!b.mines.alternate);
        assert_eq!(b.mines.host.as_deref(), Some("HOST"));
        assert_eq!(b.mine_cycle(3), Some((12, 626)));
    }

    #[test]
    fn missing_pair_or_crew_has_no_mobile_mine() {
        let b = compile(PAIR);
        let missing = compile(&format!("{PAIR}[MB]\nEnslaves=none\n[HOST]\nEnslaves=none"));
        assert_eq!(missing.mines.host, None);
        assert!(!missing.mines.convertible);
        assert!(!missing.mines.alternate);
        assert_eq!(missing.mine_cycle(3), None);
        let absent = compile("");
        assert_eq!(absent.mines.host, None);
        assert_eq!(absent.mine_cycle(3), None);
        // Sanity: the unmodified pair in the same fixture is valid.
        assert!(b.mines.convertible);
    }
}
