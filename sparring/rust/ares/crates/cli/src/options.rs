//! Startup options. The organizer explicitly chooses static inputs per process.
use crate::{
    atlas::Atlas,
    rules::{Book, Sources},
    world::*,
};
use ares_search::{Algorithm, Budget};
use std::{ffi::OsString, io, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Style {
    #[default]
    Balanced,
    Pressure,
    Control,
    Economy,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Overrides {
    pub push: Option<i32>,
    pub reserve: Option<i32>,
    pub raid: Option<i32>,
    pub risk: Option<i32>,
    pub screen: Option<i32>,
    pub timing_discount: Option<i32>,
    pub cvar_risk: Option<i32>,
    pub aggression: Option<i32>,
    pub kite_speed: Option<i32>,
    pub kite_range: Option<i32>,
    pub pack_count: Option<i32>,
    pub pack_radius: Option<i32>,
    pub support_radius: Option<i32>,
    pub rad_return: Option<i32>,
    disabled: [u64; MODULES.len().div_ceil(64)],
}
const MODULES: &[&str] = &[
    "mind",
    "mind-follow",
    "planning",
    "doctrine",
    "multistep",
    "joint",
    "adversarial",
    "reuse",
    "shift",
    "adaptive",
    "timing",
    "procurement",
    "strategy-search",
    "development",
    "pursuit",
    "disengage",
    "strike-exit",
    "cover-exit",
    "safe-return",
    "exit-corridor",
    "sentry-route",
    "outnumbered",
    "motion-track",
    "wounded-rear",
    "peel",
    "fragments",
    "cadence",
    "convoy",
    "clearance",
    "base-trade",
    "directions",
    "campaign-search",
    "campaign-pressure",
    "campaign-follow",
    "campaign-gains",
    "native-paths",
    "missile-defense",
    "production-search",
    "recovery",
    "unload",
    "haul",
    "expansion-fund",
    "spawn-control",
    "exchange",
    "descent",
    "airdrop",
    "association",
    "provenance",
    "towers",
    "squads",
    "support-window",
    "extension",
    "air-priority",
    "outpost",
    "map-budget",
    "expansion",
    "field-race",
    "containment",
    "lanes",
    "pickets",
    "field-repair",
    "infiltration",
    "spy-raids",
    "spy-entry",
    "counterespionage",
    "kiting",
    "armor-line",
    "ferry-crush",
    "volley",
    "air-cover",
    "reserve-defense",
    "captured",
    "breach",
    "escort",
    "maintain-fire",
    "maintain-move",
    "steady-posts",
    "district-cover",
    "relay-pace",
    "relay-screen",
    "barracks-door",
    "disruption",
    "memory",
    "opponent",
    "scouting",
    "security",
    "fronts",
    "economy",
    "micro",
    "specials",
    "projectiles",
    "routing",
    "superweapons",
    "formation",
    "rotation",
    "crates",
    "emergency",
    "income-search",
    "oil-race",
    "direct-approach",
    "oil-escort",
    "engineer-survey",
    "miner-safety",
    "miner-restart",
    "miner-cycle",
    "mining-range",
    "raid-intercept",
    "raid-spacing",
    "tech-path",
    "expansion-cash",
    "early-fund",
    "long-haul",
    "spy-grid",
    "guard-network",
    "mcv-handoff",
    "convoy-strength",
    "empty-miner",
    "factory-exit",
    "slave-mining",
    "search-scale",
    "search-pool",
    "campaign-muster",
    "recon-support",
    "veteran-evasion",
    "slave-capacity",
    "field-exposure",
    "column-memory",
    "mutation",
    "technology",
    "opportunity",
    "siege-shift",
    "chrono",
    "carrier-crew",
    "amphibious",
    "bayesian-intel",
    "lanchester-power",
    "timing-windows",
    "macro-director",
    "reaction-evpi",
    "strategic-pomcp",
    "bridge-repair",
    "opening-mcv",
];
impl Overrides {
    pub fn on(&self, k: &str) -> bool {
        MODULES
            .iter()
            .position(|&x| x == k)
            .is_some_and(|i| self.disabled[i / 64] & (1_u64 << (i % 64)) == 0)
    }
    fn ablate(&mut self, k: &str) -> io::Result<()> {
        let Some(i) = MODULES.iter().position(|&x| x == k) else {
            return Err(bad("unknown ablation"));
        };
        if !self.on(k) {
            return Err(bad("duplicate ablation"));
        }
        self.disabled[i / 64] |= 1_u64 << (i % 64);
        Ok(())
    }
    fn tune(&mut self, k: &str) -> io::Result<()> {
        let (key, value) = k.split_once('=').ok_or_else(|| bad("tune key=value"))?;
        let (field, bounds) = match key {
            "push" => (&mut self.push, 2..=12),
            "reserve" => (&mut self.reserve, 0..=6000),
            "raid" => (&mut self.raid, 0..=50),
            "risk" => (&mut self.risk, 0..=200),
            "screen" => (&mut self.screen, 1..=4),
            "timing_discount" => (&mut self.timing_discount, 0..=30),
            "cvar_risk" => (&mut self.cvar_risk, 0..=100),
            "aggression" => (&mut self.aggression, 50..=150),
            "kite_speed" => (&mut self.kite_speed, 1..=50),
            "kite_range" => (&mut self.kite_range, 1..=50),
            "pack_count" => (&mut self.pack_count, 3..=8),
            "pack_radius" => (&mut self.pack_radius, 2..=7),
            "support_radius" => (&mut self.support_radius, 8..=32),
            "rad_return" => (&mut self.rad_return, 5..=60),
            _ => return Err(bad("unknown tunable")),
        };
        if field.is_some() {
            return Err(bad("duplicate tunable"));
        }
        *field = Some(
            value
                .parse()
                .ok()
                .filter(|x| bounds.contains(x))
                .ok_or_else(|| bad("tunable out of range"))?,
        );
        Ok(())
    }
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Focus {
    #[default]
    Adaptive,
    Power,
    Oil,
    Factory,
    Yard,
    Refinery,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    #[default]
    Adaptive,
    Direct,
    Relay,
    Ride,
}
#[derive(Default, Clone, Copy)]
pub struct Policy {
    pub entry: Entry,
    pub focus: Focus,
    pub record_economy: bool,
    pub crates: bool,
    pub knobs: Overrides,
    pub budget: Budget,
    pub style: Style,
    pub superweapons: bool,
    pub redeploy: Option<bool>,
    pub short_game: Option<bool>,
    pub experimental_entry: bool,
}
#[derive(Default)]
pub struct Options {
    #[cfg(feature = "fixture")]
    pub prelude: Option<crate::prelude::Prelude>,
    pub policy: Policy,
    pub sources: Sources,
    pub atlas: Option<(PathBuf, String)>,
    pub metrics: Option<PathBuf>,
    pub diagnostics: Option<PathBuf>,
    pub terrain: Option<PathBuf>,
    pub inspect: Option<String>,
    pub exchange_audit: Option<PathBuf>,
    pub match_info: bool,
}
impl Options {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> io::Result<Self> {
        let mut o = Self::default();
        let mut args = args.into_iter();
        let mut seen = std::collections::BTreeSet::new();
        while let Some(flag) = args.next() {
            let k = flag.to_str().ok_or_else(|| bad("flag encoding"))?;
            if !matches!(k, "--layer" | "--ablate" | "--tune") && !seen.insert(k.to_owned()) {
                return Err(bad("duplicate flag"));
            }
            let mut read = || {
                args.next()
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| bad("missing option value"))
            };
            let string = |s: OsString| s.into_string().map_err(|_| bad("value encoding"));
            match k {
                #[cfg(feature = "fixture")]
                "--prelude" => o.prelude = Some(crate::prelude::Prelude::parse(&string(read()?)?)?),
                "--record-economy" => o.policy.record_economy = true,
                "--crates" => o.policy.crates = true,
                "--entry" => {
                    o.policy.entry = match string(read()?)?.as_str() {
                        "adaptive" => Entry::Adaptive,
                        "direct" => Entry::Direct,
                        "relay" => Entry::Relay,
                        "ride" => Entry::Ride,
                        _ => return Err(bad("unknown engineer policy")),
                    }
                }
                "--focus" => {
                    o.policy.focus = match string(read()?)?.as_str() {
                        "adaptive" => Focus::Adaptive,
                        "power" => Focus::Power,
                        "oil" => Focus::Oil,
                        "factory" => Focus::Factory,
                        "yard" => Focus::Yard,
                        "refinery" => Focus::Refinery,
                        _ => return Err(bad("unknown target policy")),
                    }
                }
                "--ablate" => o.policy.knobs.ablate(&string(read()?)?)?,
                "--tune" => o.policy.knobs.tune(&string(read()?)?)?,
                "--rules" => o.sources.base = Some(read()?.into()),
                "--art" => o.sources.art = Some(read()?.into()),
                "--layer" => o.sources.layers.push(read()?.into()),
                "--atlas" => o.atlas = Some((read()?.into(), string(read()?)?)),
                "--metrics" => o.metrics = Some(read()?.into()),
                "--terrain" => o.terrain = Some(read()?.into()),
                "--diagnostics" => o.diagnostics = Some(read()?.into()),
                "--inspect" => o.inspect = Some(string(read()?)?),
                "--exchange-audit" => o.exchange_audit = Some(read()?.into()),
                "--planner" => {
                    o.policy.budget.algorithm = match string(read()?)?.as_str() {
                        "script" => Algorithm::Script,
                        "sss" => Algorithm::Sss,
                        "pgs" => Algorithm::Pgs,
                        "uniform" => Algorithm::Uniform,
                        "asymmetric" => Algorithm::Asymmetric,
                        _ => return Err(bad("unknown planner")),
                    }
                }
                "--style" => {
                    o.policy.style = match string(read()?)?.as_str() {
                        "balanced" => Style::Balanced,
                        "control" => Style::Control,
                        "pressure" => Style::Pressure,
                        "economy" => Style::Economy,
                        _ => return Err(bad("unknown style")),
                    }
                }
                "--nodes" => {
                    o.policy.budget.nodes = string(read()?)?
                        .parse()
                        .ok()
                        .filter(|n| *n <= 4096)
                        .ok_or_else(|| bad("nodes must be 0..4096"))?
                }
                "--free" => {
                    o.policy.budget.free = string(read()?)?
                        .parse()
                        .ok()
                        .filter(|n| *n <= 8)
                        .ok_or_else(|| bad("free must be 0..8"))?
                }
                "--superweapons" => o.policy.superweapons = true,
                "--redeploy" => o.policy.redeploy = Some(true),
                "--experimental-entry" => o.policy.experimental_entry = true,
                "--short-game" => o.policy.short_game = Some(true),
                "--no-short-game" => o.policy.short_game = Some(false),
                "--match-info" => o.match_info = true,
                _ => return Err(bad("invalid option, see Ares README")),
            }
        }
        Ok(o)
    }
    pub fn load(&self) -> io::Result<(Atlas, Book)> {
        let atlas = if let Some((path, key)) = &self.atlas {
            Atlas::load(path, key)?
        } else {
            Atlas::default()
        };
        let mut book = Book::load(&self.sources, atlas.layer.as_ref())?;
        if self.match_info {
            book.load_modes(&self.sources, atlas.layer.as_ref())?;
        }
        if !atlas.rules_hash.is_empty()
            && !book.source.is_empty()
            && atlas.rules_hash != book.source
        {
            return Err(bad("atlas base rules SHA256 mismatch"));
        }
        Ok((atlas, book))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ablations_are_named_and_knobs_bounded() {
        let mut all = Overrides::default();
        for &name in MODULES {
            all.ablate(name).unwrap();
        }
        assert!(
            MODULES
                .iter()
                .all(|&name| !all.on(name) && all.ablate(name).is_err())
        );
        for &name in MODULES {
            let mut knobs = Overrides::default();
            knobs.ablate(name).unwrap();
            assert!(MODULES.iter().all(|&key| knobs.on(key) == (key != name)));
            assert_eq!(MODULES.iter().filter(|&&k| k == name).count(), 1);
        }
        for flag in [
            "--ablate bad",
            "--ablate fronts --ablate fronts",
            "--tune foo=1",
            "--tune push=1",
            "--tune reserve=6001",
            "--tune raid=-1",
            "--tune risk=201",
            "--tune screen=0",
            "--tune screen=5",
            "--tune risk=1 --tune risk=2",
        ] {
            assert!(
                Options::parse(flag.split(' ').map(OsString::from)).is_err(),
                "{flag}"
            );
        }
        let k = Options::parse(
            "--ablate fronts --ablate routing --tune push=4 --tune raid=0"
                .split(' ')
                .map(OsString::from),
        )
        .unwrap()
        .policy
        .knobs;
        assert!(k.on("memory") && !k.on("fronts") && !k.on("routing"));
        assert_eq!((k.push, k.raid), (Some(4), Some(0)));
    }
    #[test]
    fn invalid_limits_duplicates_and_missing_inputs() {
        for arg in [
            "--free 9",
            "--nodes 4097",
            "--style",
            "--planner random",
            "--atlas a",
            "--free 1 --free 2",
            "--guess",
        ] {
            assert!(
                Options::parse(arg.split(' ').map(OsString::from)).is_err(),
                "{arg}"
            );
        }
        let o = Options::parse(
            "--style pressure --planner uniform --nodes 0 --free 8 --layer a --layer b"
                .split(' ')
                .map(OsString::from),
        )
        .unwrap();
        assert_eq!(o.policy.budget.algorithm, Algorithm::Uniform);
        assert_eq!(o.policy.budget.free, 8);
        assert_eq!(o.policy.style, Style::Pressure);
        assert!(o.load().is_err());
    }
}
