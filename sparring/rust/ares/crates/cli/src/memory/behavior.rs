//! A force is counted once in the current view. A second look confirms
//! persistence, never additional production. Losing sight can preserve a
//! warning briefly, but can never be evidence of an undefended base.
use super::{Cell, Contact, Kind, SCOUT, Stats, TANK};
use std::collections::BTreeMap;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct Behavior {
    pub infantry: bool,
    /// A modest group is still clustered around a visible enemy barracks.
    pub staged: bool,
    /// The particular distant barracks watched continuously before departure.
    pub watched_guard: Option<Cell>,
    pub armor: bool,
    pub pressure: bool,
    pub expansion: bool,
    pub light: bool,
    pub site: Option<Cell>,
}

impl Behavior {
    /// The label is for diagnostics. Keep simultaneous signals for planning.
    pub fn code(self) -> &'static str {
        if self.pressure {
            "pressure"
        } else if self.infantry {
            "infantry"
        } else if self.armor {
            "armor"
        } else if self.light {
            "exposed"
        } else if self.expansion {
            "expansion"
        } else {
            "unknown"
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Sight {
    infantry: usize,
    soldiers: Vec<Cell>,
    home: Option<Cell>,
    barracks: Vec<Cell>,
    armor: usize,
    near: usize,
    heavy_near: bool,
    pub(super) miners: usize,
    refineries: usize,
    guarded: bool,
    sites: Vec<(Cell, bool)>,
    inspected: u32,
}

impl Sight {
    pub(super) fn site(&mut self, cell: Cell, kind: Kind, guarded: bool) {
        self.guarded |= guarded;
        if kind == Kind::Barracks {
            self.barracks.push(cell);
        }
        self.refineries += usize::from(kind == Kind::Refinery);
        let production = matches!(kind, Kind::Barracks | Kind::Factory);
        if production || matches!(kind, Kind::ConYard | Kind::Refinery | Kind::Economy) {
            self.sites.push((cell, production));
        }
    }

    pub(super) fn mobile(&mut self, c: &Contact, s: Stats, tank: bool, home: Cell) {
        let name = c.code.as_str();
        if SCOUT.contains(&name) {
            return;
        }
        let foot = c.category == "infantry" && !s.spy && !s.engineer && !s.demolition;
        if foot {
            self.infantry += 1;
            self.soldiers.push(c.cell);
            self.home = Some(home);
        }
        self.armor += usize::from(!foot && !s.air && !s.naval && (tank || TANK.contains(&name)));
        self.guarded |= !foot;
        if home.d(c.cell) <= 24 * 24 {
            self.near += 1;
            self.heavy_near |= !foot;
        }
    }

    /// A garrison is evidence of infantry, but by itself does not warrant
    /// rushing the radar. Three soldiers outside the production area or any
    /// contact near home release the precaution immediately. Use a single
    /// barracks so that two unrelated patrols cannot hide each other.
    fn staged(&self) -> bool {
        self.near == 0
            && (6..10).contains(&self.infantry)
            && self.soldiers.len() == self.infantry
            && self.barracks.iter().any(|&b| self.clustered_at(b))
    }

    fn clustered_at(&self, b: Cell) -> bool {
        self.soldiers
            .iter()
            .filter(|p| b.d(**p) > 8 * 8)
            .take(3)
            .count()
            < 3
    }

    /// Do not join a forward barracks and a remote refinery or combine
    /// different scout visits. Choose a stable pair independent of alias order.
    fn anchors(&self, prior: Option<(Cell, Cell)>) -> Option<(Cell, Cell)> {
        if let Some((a, b)) = prior
            && self.sites.contains(&(a, true))
            && self.sites.iter().any(|s| s.0 == b)
        {
            return prior;
        }
        // Only attempted below the 128-hostile truncation boundary.
        self.sites
            .iter()
            .filter(|s| s.1)
            .filter_map(|&(a, _)| {
                let b = self
                    .sites
                    .iter()
                    .map(|s| s.0)
                    .filter(|&b| b != a && a.d(b) <= 16 * 16)
                    .min()?;
                Some((a, b))
            })
            .min()
    }

    pub(super) fn diagnostic(&self, b: Behavior) -> serde_json::Value {
        serde_json::json!({
            "code":b.code(), "infantry":b.infantry, "staged":b.staged, "armor":b.armor, "pressure":b.pressure,
            "watchedGuard":b.watched_guard.map(|Cell(x, y)| [x, y]),
            "expansion":b.expansion, "light":b.light, "inspectedFrames":self.inspected,
            "seen":{"infantry":self.infantry,"armor":self.armor,"near":self.near,
                "miners":self.miners,"refineries":self.refineries,"guarded":self.guarded}
        })
    }
}

const GAP: u32 = 64;
const CONFIRM: u32 = 64;
const HOLD: u32 = 128;
const INSPECT: u32 = 160;

#[derive(Default)]
struct Signal {
    start: Option<u32>,
    confirmed: Option<u32>,
}

impl Signal {
    fn update(&mut self, now: u32, present: bool, urgent: bool) -> bool {
        if present {
            let start = *self.start.get_or_insert(now);
            if urgent || now - start >= CONFIRM {
                self.confirmed = Some(now);
            }
        } else {
            self.start = None;
        }
        self.confirmed.is_some_and(|t| now - t <= HOLD)
    }
}

#[derive(Default)]
pub(super) struct Watch {
    last: Option<u32>,
    infantry: Signal,
    armor: Signal,
    expansion: Signal,
    pressure: Signal,
    base: Option<(Cell, Cell)>,
    barracks_since: BTreeMap<Cell, (usize, u32)>,
    start: u32,
}

impl Watch {
    pub(super) fn sample(&mut self, now: u32, s: &mut Sight, complete: bool) -> Behavior {
        if self.last.is_some_and(|t| now < t || now - t > GAP) {
            *self = Self::default();
        }
        self.last = Some(now);
        let infantry = self.infantry.update(now, s.infantry >= 6, s.infantry >= 10);
        let armor = self.armor.update(now, s.armor >= 3, s.armor >= 5);
        let pressure = self.pressure.update(now, s.near >= 3 || s.heavy_near, true);
        // A refinery and its free miner are one economy, not two workers.
        let expansion = self
            .expansion
            .update(now, s.refineries >= 2 || s.miners >= 3, false);
        let safe = complete
            && !s.guarded
            && s.near == 0
            && s.infantry <= 3
            && !pressure
            && !infantry
            && !armor;
        let base = if safe { s.anchors(self.base) } else { None };
        if self.base != base {
            self.base = base;
            self.start = now;
        }
        s.inspected = if base.is_some() { now - self.start } else { 0 };
        let staged = complete && infantry && s.staged();
        // A freshly assembled column must not inherit the time spent watching
        // an empty site. Without recruitment data even a small change in the
        // count can be the leading edge of a rush.
        if complete && !s.guarded && !pressure && !armor && s.staged() {
            self.barracks_since.retain(|b, (count, _)| {
                *count == s.infantry
                    && s.barracks.contains(b)
                    && s.clustered_at(*b)
                    && s.home.is_some_and(|home| home.d(*b) > 24 * 24)
            });
            for &b in &s.barracks {
                if s.home.is_some_and(|home| home.d(b) > 24 * 24) && s.clustered_at(b) {
                    self.barracks_since.entry(b).or_insert((s.infantry, now));
                }
            }
        } else {
            self.barracks_since.clear();
        }
        let watched_guard = self
            .barracks_since
            .iter()
            .find_map(|(&b, &(_, since))| (now - since >= INSPECT).then_some(b));
        Behavior {
            infantry,
            staged,
            watched_guard,
            armor,
            pressure,
            expansion,
            light: s.inspected >= INSPECT,
            site: base.filter(|_| s.inspected >= INSPECT).map(|a| a.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, memory::Memory, options::Policy, rules::Book, strategic::Intel,
        world::World,
    };
    use serde_json::json;

    fn open_base() -> Sight {
        let mut s = Sight::default();
        s.site(Cell(50, 50), Kind::Factory, false);
        s.site(Cell(56, 50), Kind::Refinery, false);
        s
    }

    #[test]
    fn a_guard_at_a_barracks_is_not_an_outgoing_column() {
        let mut watch = Watch::default();
        let mut s = Sight {
            infantry: 6,
            soldiers: vec![Cell(58, 50); 6],
            ..Default::default()
        };
        s.site(Cell(50, 50), Kind::Barracks, false);
        watch.sample(0, &mut s, true);
        let at_home = watch.sample(64, &mut s, true);
        assert!(at_home.infantry && at_home.staged);
        assert!(!watch.sample(80, &mut s, false).staged, "truncated view");
        s.near = 1;
        assert!(!watch.sample(96, &mut s, true).staged, "near us");
        s.near = 0;
        s.soldiers[..2].fill(Cell(59, 50));
        assert!(watch.sample(112, &mut s, true).staged);
        s.soldiers[2] = Cell(59, 50);
        s.site(Cell(67, 50), Kind::Barracks, false);
        assert!(!watch.sample(128, &mut s, true).staged, "three march out");
        s.soldiers.fill(Cell(50, 50));
        assert!(watch.sample(144, &mut s, true).staged, "returned");
        s.infantry = 10;
        s.soldiers.resize(10, Cell(50, 50));
        assert!(!watch.sample(160, &mut s, true).staged, "large crowd");
        s.infantry = 6;
        s.soldiers.truncate(6);
        s.barracks.clear();
        assert!(
            !watch.sample(176, &mut s, true).staged,
            "no visible barracks"
        );
    }

    fn garrison(site: Cell) -> Sight {
        let mut s = Sight {
            home: Some(Cell(10, 10)),
            soldiers: vec![site; 6],
            infantry: 6,
            ..Default::default()
        };
        s.site(site, Kind::Barracks, false);
        s
    }

    #[test]
    fn guards_require_the_same_distant_barracks_and_current_cluster() {
        let mut w = Watch::default();
        let (a, b) = (Cell(60, 60), Cell(40, 40));
        let mut s = garrison(a);
        for t in [0, 64, 128, 144, 160] {
            let r = w.sample(t, &mut s, true);
            assert_eq!(r.watched_guard, (t == 160).then_some(a), "t={t}");
            assert_eq!(r.staged, t >= 64, "t={t}");
            assert!(!r.light);
        }
        let mut s = garrison(b);
        s.site(a, Kind::Barracks, false);
        for t in [176, 224, 288, 336] {
            s.barracks.reverse();
            let r = w.sample(t, &mut s, true);
            assert!(r.staged);
            assert_eq!(r.watched_guard, (t == 336).then_some(b), "t={t}");
        }
        s.soldiers[..3].fill(Cell(50, 50));
        assert_eq!(w.sample(352, &mut s, true).watched_guard, None);
    }

    #[test]
    fn an_accumulating_garrison_must_settle_before_an_early_wave() {
        let site = Cell(60, 60);
        let mut w = Watch::default();
        let mut s = garrison(site);
        for (t, count) in [
            (0, 6),
            (64, 6),
            (128, 7),
            (160, 8),
            (208, 9),
            (272, 9),
            (336, 9),
        ] {
            s.infantry = count;
            s.soldiers.resize(count, site);
            assert_eq!(w.sample(t, &mut s, true).watched_guard, None, "t={t}");
        }
        assert_eq!(w.sample(368, &mut s, true).watched_guard, Some(site));
        s.soldiers[..3].fill(Cell(70, 70));
        assert_eq!(w.sample(384, &mut s, true).watched_guard, None);
        s.soldiers.fill(site);
        assert_eq!(w.sample(400, &mut s, true).watched_guard, None);
    }

    #[test]
    fn guarded_window_closes_on_threats_or_interrupted_observation() {
        let site = Cell(60, 60);
        for case in [
            "gun",
            "vehicle",
            "local",
            "fog",
            "truncated",
            "jump",
            "nearby",
        ] {
            let mut w = Watch::default();
            for t in [0, 64, 128, 160] {
                w.sample(t, &mut garrison(site), true);
            }
            let mut s = garrison(site);
            match case {
                "gun" => s.site(Cell(58, 60), Kind::Defense, true),
                "vehicle" => {
                    s.guarded = true;
                    s.armor = 1;
                }
                "local" => s.near = 1,
                "fog" => s.barracks.clear(),
                "nearby" => {
                    s.home = Some(Cell(36, 60));
                    s.soldiers.fill(Cell(64, 60));
                }
                _ => {}
            }
            let t = if case == "jump" { 240 } else { 176 };
            assert_eq!(
                w.sample(t, &mut s, case != "truncated").watched_guard,
                None,
                "{case}"
            );
            for dt in [16, 80, 144, 176] {
                let b = w.sample(t + dt, &mut garrison(site), true);
                assert_eq!(
                    b.watched_guard,
                    (dt == 176).then_some(site),
                    "{case} dt={dt}"
                );
            }
        }
    }

    #[test]
    fn partial_scouting_confirms_groups_without_adding_repeated_sightings() {
        for (case, foot, armor, miners, refineries, code) in [
            ("patrol", 5, 2, 2, 1, "unknown"),
            ("mass", 6, 0, 0, 0, "infantry"),
            ("armor", 0, 3, 0, 0, "armor"),
            ("miners", 0, 0, 3, 0, "expansion"),
            ("refineries", 0, 0, 0, 2, "expansion"),
        ] {
            let mut w = Watch::default();
            for t in [0, 0, 32, 64, 96, 128, 160, 192] {
                let mut s = Sight {
                    infantry: foot,
                    armor,
                    miners,
                    refineries,
                    ..Default::default()
                };
                let b = w.sample(t, &mut s, true);
                assert_eq!(
                    b.code(),
                    if t < 64 { "unknown" } else { code },
                    "{case} t={t} {s:?}"
                );
            }
        }
    }

    #[test]
    fn immediate_warnings_survive_brief_fog_then_expire_without_reconfirmation() {
        let mut w = Watch::default();
        let mut attack = Sight {
            infantry: 10,
            armor: 5,
            near: 3,
            ..Default::default()
        };
        let warning = w.sample(0, &mut attack, false);
        assert!(warning.infantry && warning.armor && warning.pressure);
        assert_eq!(warning.code(), "pressure");
        for t in [32, 64, 96, 128] {
            assert_eq!(w.sample(t, &mut Sight::default(), true), warning, "t={t}");
        }
        assert_eq!(
            w.sample(144, &mut Sight::default(), true),
            Behavior::default()
        );
    }

    #[test]
    fn exposure_requires_dense_coverage_and_restarts_after_contradiction() {
        let mut w = Watch::default();
        for t in (0..=160).step_by(32) {
            assert_eq!(w.sample(t, &mut open_base(), true).light, t == 160, "t={t}");
        }
        let mut attack = open_base();
        attack.near = 3;
        assert_eq!(w.sample(192, &mut attack, true).code(), "pressure");
        for t in (224..=512).step_by(32) {
            assert_eq!(w.sample(t, &mut open_base(), true).light, t == 512, "t={t}");
        }
        assert!(
            !w.sample(544, &mut open_base(), false).light,
            "truncated view"
        );
        assert!(!w.sample(576, &mut open_base(), true).light);
    }

    #[test]
    fn isolated_outpost_and_new_sites_do_not_disrupt_an_existing_pair() {
        let mut w = Watch::default();
        for t in (0..=160).step_by(32) {
            let mut s = open_base();
            s.site(Cell(5, 5), Kind::Barracks, false);
            if t >= 96 {
                s.site(Cell(8, 5), Kind::Factory, false);
                s.sites.reverse();
            }
            assert_eq!(w.sample(t, &mut s, true).light, t == 160, "t={t}");
        }
        assert!(!w.sample(192, &mut Sight::default(), true).light);
        assert!(!w.sample(224, &mut open_base(), true).light);
    }

    #[test]
    fn missing_distant_or_changing_anchors_never_prove_exposure() {
        for (case, other) in [
            ("one", None),
            ("duplicate", Some(50)),
            ("remote", Some(80)),
            ("moving", Some(52)),
            ("fort", Some(55)),
        ] {
            let mut w = Watch::default();
            for t in (0..=384).step_by(32) {
                let mut s = Sight::default();
                s.site(Cell(50, 50), Kind::Barracks, false);
                if let Some(x) = other {
                    let x = if case == "moving" {
                        x + (t / 32) as i32
                    } else {
                        x
                    };
                    s.site(Cell(x, 50), Kind::ConYard, false);
                }
                if case == "fort" {
                    s.site(Cell(55, 55), Kind::Defense, true);
                }
                assert!(!w.sample(t, &mut s, true).light, "{case} t={t} {s:?}");
            }
        }
    }

    #[test]
    fn rewinding_or_skipping_observations_resets_signals_and_inspection() {
        for jump in [127, 353] {
            let mut w = Watch::default();
            for t in (128..=288).step_by(32) {
                let mut s = open_base();
                s.miners = 3;
                let b = w.sample(t, &mut s, true);
                if t == 288 {
                    assert!(b.light && b.expansion);
                }
            }
            assert_eq!(
                w.sample(jump, &mut open_base(), true),
                Behavior::default(),
                "{jump}"
            );
        }
    }

    #[test]
    fn observes_each_rival_separately_and_ignores_stale_contacts() {
        let mut m = Memory::default();
        let b = Book::default();
        let g = Geography::default();
        let policy = Policy::default();
        for t in (0..=352).step_by(32) {
            let mut enemies = vec![
                json!({"id":"a","owner":"first","type":"NAHAND","category":"building","x":55,"y":55}),
                json!({"id":"b","owner":"first","type":"NAREFN","category":"building","x":60,"y":55}),
                json!({"id":"c","owner":"second","type":"DOG","category":"infantry","x":8,"y":6}),
            ];
            if t <= 64 {
                for n in 0..6 {
                    enemies.push(
                        json!({"id":format!("s{t}_{n}"),"owner":"second","type":"E2",
                        "category":"infantry","x":10+n,"y":9}),
                    );
                }
            }
            let v = json!({"tick":t/16,"frame":t,"rally":[5,5],"units":[],"buildings":[],
                "actions":[],"enemies":enemies,"neutralBuildings":[],"production":[],"terrain":[]});
            let w = World::read(&v).unwrap();
            let mut i = Intel::read(&w, &b, policy);
            m.observe(&w, &g, &b, &mut i, policy);
            let first = &i.knowledge.enemies["first"];
            assert_eq!(first.behavior.light, t >= 160, "t={t} {:?}", first.sight);
            assert_eq!(first.recruits, None, "no yard");
            let second = &i.knowledge.enemies["second"];
            assert_eq!(
                second.behavior.pressure,
                t <= 192,
                "t={t} {:?}",
                second.sight
            );
            assert_eq!(second.behavior.infantry, (64..=192).contains(&t), "t={t}");
            assert_eq!(second.sight.infantry, if t <= 64 { 6 } else { 0 }, "t={t}");
            if t == 352 {
                assert!(second.foot > 1, "stale soldiers remain in the asset ledger");
                let d = i.knowledge.diagnostic();
                assert_eq!(d["owners"][0]["behavior"]["code"], "exposed");
                assert_eq!(d["owners"][1]["behavior"]["code"], "unknown");
            }
        }
    }
}
