//! Startup options. The organizer explicitly chooses static inputs per process.
use crate::{
    atlas::Atlas,
    rules::{Book, Sources},
    world::*,
};
use buro_search::{Algorithm, Budget};
use std::{collections::HashMap, ffi::OsString, io, path::PathBuf, sync::LazyLock};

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
    pub params: crate::params::Params,
    disabled: ModuleMask,
}
pub const MODULES: &[&str] = &[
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
    "outlook-rates",
    "strategy-simulation",
    "pursuit",
    "disengage",
    "strike-exit",
    "cover-exit",
    "safe-return",
    "exit-corridor",
    "sentry-route",
    "outnumbered",
    "post-fallback",
    "motion-track",
    "wounded-rear",
    "peel",
    "fragments",
    "cadence",
    "convoy",
    "clearance",
    "base-trade",
    "last-site",
    "opening-fire",
    "post-cover",
    "directions",
    "campaign-search",
    "campaign-pressure",
    "campaign-follow",
    "campaign-gains",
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
    "outpost",
    "map-budget",
    "expansion",
    "field-race",
    "containment",
    "lanes",
    "pickets",
    "field-repair",
    "infiltration",
    "spy-entry",
    "counterespionage",
    "kiting",
    "armor-line",
    "ferry-crush",
    "volley",
    "parasite-fire",
    "parasite-denial",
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
    "spy-grid",
    "guard-network",
    "mcv-handoff",
    "convoy-strength",
    "empty-miner",
    "factory-exit",
    "slave-mining",
    "search-scale",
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
    "strategic-pomcp",
    "bridge-repair",
    "opening-mcv",
    "runtime-island",
    "megawealth",
    "island-rocketeer",
    "live-survey",
    "seat-belief",
    "muster",
    "industry",
    "miner-unjam",
    "dock-lane",
    "muster-rush",
    "early-barracks",
    "rush-sentries",
    "crowd-counter",
    "mass-defense",
    "rush-thrift",
    "first-wave",
    "style-belief",
    "firing-line",
    "site-plan",
    "open-doors",
    "rush-refinery",
    "harvester-crush",
    "rush-bunkers",
    "riposte",
    "live-lanes",
    "two-lines",
    "storm",
    "prospect",
    "industry-odds",
    "growth-parity",
    "crowd-memory",
    "specialist-first",
    "queue-focus",
    "queue-margin",
    "slip-order",
    "lane-order",
    "few-seals",
    "wake-robots",
    "first-ferry",
    "boat-rounds",
    "tech-page",
    "poor-trip",
    "oil-purse",
    "walk-aboard",
    "tank-ashore",
    "beach-watch",
    "yard-order",
    "yard-busy",
    "brisk-march",
    "dock-turn",
    "radar-claim",
    "long-floor",
    "bulwark",
    "siege-mass",
    "blackout",
    "air-siege",
    "yard-duck",
    "stand-fast",
    "hollow-base",
    "rifle-rush",
    "pack-patience",
    "guard-hunt",
    "trip-memory",
    "reactor-reach",
    "reactor-prize",
    "full-wing",
    "siege-muster",
    "ship-first",
    "deck-detour",
    "deck-stuck",
    "sweep-lesson",
    "blockade-fire",
    "rich-decks",
    "rush-wall",
    "last-mile",
    "shore-prior",
    "ore-prior",
    "ore-memory",
    "ore-colony",
    "idle-money",
    "fort-weight",
    "seal-wave",
    "horde-escort",
    "direct-attack",
    "sea-remnant",
    "queue-finish",
    "late-trip",
    "blind-fire",
    "site-flags",
    "map-edge",
    "deck-nerve",
    "seat-list",
    "usual-duel",
    "dropped-attack",
    "sea-scout",
    "one-sale",
    "lifeline",
    "orphan-pack",
    "hover-prey",
    "fresh-berth",
    "deck-lane",
    "deck-cull",
    "finale",
    "last-storm",
    "last-sale",
    "dead-wells",
    "oil-raid",
    "counter-battery",
    "siege-chase",
    "deck-first",
    "seat-boats",
    "robot-power",
    "yard-shelter",
    "lurker-hunt",
    "landing-memory",
    "yard-patience",
    "zone-guard",
    "zone-risk",
    "zone-yard",
    "halt-clock",
    "lean-landing",
    "wave-reach",
    "crowd-specialist",
    "specialist-insurance",
    "no-airstrike",
    "packed-factory",
    "eruption",
    "rad-hunt",
    "bomb-charge",
    "lull-growth",
    "clinic",
    "riposte-clock",
    "field-caution",
    "recruit-safety",
    "field-intercept",
    "counter-orders",
    "armor-gap",
    "shock-troops",
    "missile-line",
    "last-miner",
    "split-guard",
    "loss-audit",
    "armor-forecast",
    "engine-storm",
    "hostile-bunkers",
    "engine-workers",
    "line-first",
    "cash-in",
    "lean-garrison",
    "home-call",
    "line-assault",
    "commando-ride",
    "liquidate",
    "depot-repair",
    "full-sites",
    "sea-land",
    "sea-chain",
    "soviet-fleet",
    "yuri-economy",
    "yuri-boomers",
    "yuri-disks",
    "torpedo-pack",
    "torpedo-angles",
    "torpedo-stalemate",
    "dreadnoughts",
    "fleet-scout",
    "coast-patrol",
    "beachhead",
    "shore-industry",
    "dolphins",
    "robot-tanks",
    "sea-landing",
    "sea-pack",
    "dolphin-ram",
    "dolphin-depth",
    "ship-repair",
    "pack-muster",
    "divers-first",
    "dock-stand",
    "order-source",
    "convoy-hold",
    "vanguard",
    "ore-guard",
    "haul-purse",
    "armor-prior",
    "armor-lane",
    "camera-plane",
    "armor-early",
    "spare-yard",
    "close-ranks",
    "ranks-muster",
    "steady-muster",
    "cheap-line",
    "tank-match",
    "long-stock",
    "first-look",
    "early-miner",
    "more-hands",
    "cash-flow",
    "idle-barracks",
    "early-ranks",
    "men-anyway",
    "dig-in",
    "hounds",
    "short-haul",
    "half-way",
    "camp-gun",
    "gun-site",
    "lone-march",
    "kennel",
    "rocket-hunt",
    "near-side",
    "airship",
    "one-line",
    "shore-walk",
    "small-raid",
    "hover-start",
    "sail-together",
    "flank-crossing",
    "drone-works",
    "call-back",
    "fallen-houses",
    "hover-muster",
    "fine-search",
    "rush-surplus",
    "rush-wells",
    "beheaded",
    "hover-scout",
    "sea-dock",
    "crowd-decks",
    "known-graves",
    "one-works",
    "sea-roof",
    "siege-first",
    "spare-control",
    "sea-blockade",
    "deck-shore",
    "deck-volley",
    "sea-shelling",
    "sea-eye",
    "shore-cannon",
    "robot-crush",
    "robot-guard",
    "sea-forming",
    "sea-search",
    "sea-commandos",
    "sea-storm",
    "sea-miners",
    "sea-oil",
    "jet-hunt",
    "robot-rush",
    "seal-raid",
    "fort-siege",
    "sea-decks",
    "map-book",
    "oil-page",
    "adaptive-opponent",
    "defogger",
    "camp-safety",
    "early-response",
    "squad-position",
    "mutual-fire",
    "fire-cycles",
    "squad-march",
    "forward-industry",
    "beach-fire",
    "mass-landing",
    "duel-volley",
    "armor-output",
    "armor-screen",
    "miner-counter",
    "parasite-report",
    "volley-focus",
    "volley-contact",
    "volley-stage",
    "volley-drill",
    "volley-fund",
    "held-sector",
    "camp-guard",
    "camp-range",
    "yard-relocation",
    "depot-retire",
    "volley-anchor",
    "volley-sentry",
    "stable-units",
    "quiet-ranks",
];
/// One bit per module.
pub type ModuleMask = [u64; MODULES.len().div_ceil(64)];

/// Every policy consults the same immutable registry. The map is only used
/// for lookup: bit numbers, diagnostics and tie breaks follow MODULES order.
fn module_index(key: &str) -> Option<usize> {
    static INDEX: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| {
        MODULES
            .iter()
            .enumerate()
            .map(|(i, &name)| (name, i))
            .collect()
    });
    INDEX.get(key).copied()
}

thread_local! {
    static MODULE_TRACE: std::cell::Cell<Option<ModuleMask>> = const { std::cell::Cell::new(None) };
}

pub fn start_module_trace() {
    MODULE_TRACE.with(|cell| cell.set(Some(Default::default())));
}

pub fn finish_module_trace() -> ModuleMask {
    MODULE_TRACE.with(|cell| cell.replace(None).unwrap_or_default())
}

impl Overrides {
    pub fn on(&self, k: &str) -> bool {
        let Some(i) = module_index(k) else {
            debug_assert!(false, "unknown module {k}");
            return false;
        };
        let enabled = self.disabled[i / 64] & (1_u64 << (i % 64)) == 0;
        if enabled {
            MODULE_TRACE.with(|cell| {
                if let Some(mut mask) = cell.get()
                    && i / 64 < mask.len()
                {
                    mask[i / 64] |= 1_u64 << (i % 64);
                    cell.set(Some(mask));
                }
            });
        }
        enabled
    }
    pub fn disabled_modules(&self) -> Vec<&'static str> {
        MODULES
            .iter()
            .enumerate()
            .filter_map(|(i, &name)| {
                (self.disabled[i / 64] & (1_u64 << (i % 64)) != 0).then_some(name)
            })
            .collect()
    }
    pub fn get(&self, p: crate::params::P) -> i32 {
        self.params.get(p)
    }
    fn ablate(&mut self, k: &str) -> io::Result<()> {
        let Some(i) = module_index(k) else {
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
        if !crate::params::SPECS.iter().any(|s| s.name == key) {
            return Err(bad("unknown param"));
        }
        let value = value
            .parse::<i32>()
            .map_err(|_| bad("param out of range"))?;
        self.params.set(key, value)
    }
    fn load_params(&mut self, path: PathBuf) -> io::Result<()> {
        use std::io::Read;
        let mut data = Vec::new();
        std::fs::File::open(&path)?
            .take((64 << 10) + 1)
            .read_to_end(&mut data)?;
        if data.len() > 64 << 10 {
            return Err(bad("params file too large"));
        }
        let doc: serde_json::Value =
            serde_json::from_slice(&data).map_err(|_| bad("params file is not JSON"))?;
        let table = doc
            .as_object()
            .ok_or_else(|| bad("params file not object"))?;
        for (key, value) in table {
            match key.as_str() {
                "params" => {
                    let entries = value
                        .as_object()
                        .ok_or_else(|| bad("params field not object"))?;
                    for (name, v) in entries {
                        let value = v.as_i64().ok_or_else(|| bad("param not integer"))?;
                        let value = i32::try_from(value).map_err(|_| bad("param out of range"))?;
                        self.params.set(name, value)?;
                    }
                }
                "note" => {
                    if value.as_str().is_none_or(|s| s.len() > 256) {
                        return Err(bad("bad params note"));
                    }
                }
                _ => return Err(bad("unknown params key")),
            }
        }
        if !table.contains_key("params") {
            return Err(bad("missing params key"));
        }
        Ok(())
    }
}

/// Deterministic `--describe` document: registry schema plus accepted enums.
pub fn describe() -> serde_json::Value {
    serde_json::json!({
        "format": 1,
        "registry": crate::params::Params::registry_digest(),
        "modules": MODULES,
        "params": crate::params::SPECS.iter().map(|s| serde_json::json!({
            "name": s.name,
            "module": s.module,
            "default": s.default,
            "min": s.min,
            "max": s.max,
            "scale": s.scale.tag(),
            "unit": s.unit,
            "doc": s.doc,
        })).collect::<Vec<_>>(),
        "constraints": crate::params::CONSTRAINTS.iter().map(|(a, b)| [a.name(), b.name()]).collect::<Vec<_>>(),
        "styles": ["balanced", "control", "pressure", "economy"],
        "planners": ["script", "sss", "pgs", "uniform", "asymmetric"],
    })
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
/// Extra tactics are opt-in by stock ID. A missing mode uses the original playbook.
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum MatchMode {
    #[default]
    Standard,
    NavalWar,
    Megawealth,
}

impl MatchMode {
    pub fn from_info(info: &serde_json::Value) -> Self {
        let mode = &info["mode"];
        match (mode["domain"].as_str(), mode["id"].as_str()) {
            (Some("yr"), Some("navalwar")) => Self::NavalWar,
            (Some("yr"), Some("megawealth")) => Self::Megawealth,
            _ => Self::Standard,
        }
    }
}

impl Policy {
    pub fn megawealth(&self) -> bool {
        self.mode == MatchMode::Megawealth && self.knobs.on("megawealth")
    }

    // Megawealth shares the island and transport tactics, but not the naval-only economy.
    pub fn maritime(&self) -> bool {
        self.mode == MatchMode::NavalWar || self.megawealth() || self.sealed
    }
}

#[derive(Default, Clone, Copy)]
pub struct Policy {
    pub algorithms: buro_strategy::Algorithms,
    pub mode: MatchMode,
    /// Water parts the seats, whatever the mode is called.
    pub sealed: bool,
    /// A fresh proposal shared by the tactical assignments and all buyers.
    pub(crate) raid: crate::raiders::Brief,
    pub(crate) gains: crate::infiltration::Gains,
    /// Our riflemen stand before the walls in his base.
    pub breach: bool,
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
    /// Observe from the start but delay the experimental decisions.
    pub response_from: u32,
    pub director_tau: u32,
    pub director_seed: u64,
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
    pub learn_log: Option<PathBuf>,
    pub terrain: Option<PathBuf>,
    pub inspect: Option<String>,
    pub exchange_audit: Option<PathBuf>,
    pub match_info: bool,
    pub describe: bool,
    pub tap: Option<PathBuf>,
}
impl Options {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> io::Result<Self> {
        let mut o = Self::default();
        let args: Vec<OsString> = args.into_iter().collect();
        if args.iter().any(|a| a == "--describe") {
            if args.len() != 1 {
                return Err(bad("--describe excludes other flags"));
            }
            o.describe = true;
            return Ok(o);
        }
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
                "--params" => o.policy.knobs.load_params(read()?.into())?,
                "--rules" => o.sources.base = Some(read()?.into()),
                "--art" => o.sources.art = Some(read()?.into()),
                "--layer" => o.sources.layers.push(read()?.into()),
                "--atlas" => o.atlas = Some((read()?.into(), string(read()?)?)),
                "--metrics" => o.metrics = Some(read()?.into()),
                "--terrain" => o.terrain = Some(read()?.into()),
                "--diagnostics" => o.diagnostics = Some(read()?.into()),
                "--learn-log" => o.learn_log = Some(read()?.into()),
                "--response-from" => {
                    o.policy.response_from = string(read()?)?
                        .parse()
                        .map_err(|_| bad("response-from must be a frame in 0..4294967295"))?
                }
                "--director-tau" => {
                    o.policy.director_tau = string(read()?)?
                        .parse()
                        .ok()
                        .filter(|n| *n <= 100_000)
                        .ok_or_else(|| bad("director-tau must be 0..100000"))?
                }
                "--director-seed" => {
                    o.policy.director_seed = string(read()?)?
                        .parse()
                        .map_err(|_| bad("director-seed must be u64"))?
                }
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
                "--tap" => o.tap = Some(read()?.into()),
                _ => return Err(bad("invalid option, see Buro README")),
            }
        }
        o.policy.knobs.params.validate()?;
        if o.tap.is_some() && (o.exchange_audit.is_some() || o.inspect.is_some()) {
            return Err(bad("--tap excludes --exchange-audit and --inspect"));
        }
        if o.learn_log.is_some() && (o.exchange_audit.is_some() || o.inspect.is_some()) {
            return Err(bad("--learn-log excludes --exchange-audit and --inspect"));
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
    fn mode_requires_an_explicit_stock_id() {
        for (domain, id, expected) in [
            ("yr", "navalwar", MatchMode::NavalWar),
            ("yr", "megawealth", MatchMode::Megawealth),
            ("yr", "battle", MatchMode::Standard),
            ("yr", "meatgrind", MatchMode::Standard),
            ("yr", "custom", MatchMode::Standard),
            ("custom", "megawealth", MatchMode::Standard),
            ("custom", "navalwar", MatchMode::Standard),
        ] {
            let info =
                serde_json::json!({"mode":{"domain":domain, "id":id,"modeClass":"ManBattle"}});
            assert_eq!(MatchMode::from_info(&info), expected, "{domain}:{id}");
        }
        assert_eq!(
            MatchMode::from_info(&serde_json::Value::Null),
            MatchMode::Standard
        );
    }

    #[test]
    fn registry_is_shared_but_policy_masks_are_private() {
        for (i, &name) in MODULES.iter().enumerate() {
            assert_eq!(module_index(name), Some(i), "{name}");
        }
        for bad in ["", "FRONTS", "fronts ", "unregistered"] {
            assert_eq!(module_index(bad), None, "{bad:?}");
        }
        let mut first = Overrides::default();
        let last = *MODULES.last().unwrap();
        first.ablate(last).unwrap();
        assert!(!first.on(last));
        assert!(Overrides::default().on(last));
    }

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
            "--ablate relay-screen",
            "--ablate barracks-door",
            "--tune foo=1",
            "--tune push=4",
            "--tune campaign.push_offset=7",
            "--tune economy.reserve_calm=6001",
            "--tune campaign.raid_share_pct=-1",
            "--tune fronts.gate_risk_pct=201",
            "--tune intercept.missile_layers=0",
            "--tune intercept.missile_layers=5",
            "--tune fronts.gate_risk_pct=1 --tune fronts.gate_risk_pct=2",
            "--tune fronts.push_min=7",
            "--tune fronts.push_rich_max=3",
        ] {
            assert!(
                Options::parse(flag.split(' ').map(OsString::from)).is_err(),
                "{flag}"
            );
        }
        let k = Options::parse(
            "--ablate fronts --ablate micro --tune campaign.push_offset=1 --tune campaign.raid_share_pct=0"
                .split(' ')
                .map(OsString::from),
        )
        .unwrap()
        .policy
        .knobs;
        assert!(k.on("memory") && !k.on("fronts") && !k.on("micro"));
        use crate::params::P;
        assert_eq!(k.get(P::CampaignPushOffset), 1);
        assert_eq!(k.get(P::CampaignRaidSharePct), 0);
        assert_eq!(k.get(P::FrontsPushMin), 2);
    }
    fn params_file(content: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("buro-params-{}", std::process::id()));
        std::fs::write(&path, content).unwrap();
        path
    }
    #[test]
    fn params_file_and_describe() {
        use crate::params::P;
        let valid = params_file(
            r#"{"note":"run 7","params":{"economy.reserve_calm":300,"fronts.push_min":1,"fronts.push_max":9}}"#,
        );
        let o = Options::parse([OsString::from("--params"), OsString::from(&valid)]).unwrap();
        assert_eq!(o.policy.knobs.get(P::EconomyReserveCalm), 300);
        assert_eq!(o.policy.knobs.get(P::FrontsPushMax), 9);
        for (content, extra) in [
            (r#"{"params":{"no.such":1}}"#, vec![]),
            (r#"{"params":{"economy.reserve_calm":6001}}"#, vec![]),
            (r#"{"params":{"fronts.push_min":8}}"#, vec![]),
            (r#"{"other":{}}"#, vec![]),
            (r#"{"params":{},"note":1}"#, vec![]),
            ("[1,2]", vec![]),
            (
                r#"{"params":{"economy.reserve_calm":300}}"#,
                vec!["--tune", "economy.reserve_calm=400"],
            ),
        ] {
            let path = params_file(content);
            let args: Vec<OsString> = extra
                .iter()
                .map(OsString::from)
                .chain([OsString::from("--params"), OsString::from(&path)])
                .collect();
            assert!(Options::parse(args).is_err(), "{content}");
        }
        let big = params_file(&format!(
            r#"{{"params":{{}},"note":"{}"}}"#,
            "x".repeat(70_000)
        ));
        assert!(Options::parse([OsString::from("--params"), OsString::from(&big)]).is_err());
        std::fs::remove_file(valid).ok();
        let doc = describe();
        assert_eq!(doc["format"], 1);
        assert_eq!(
            doc["params"].as_array().unwrap().len(),
            crate::params::SPECS.len()
        );
        assert_eq!(doc["modules"].as_array().unwrap().len(), MODULES.len());
        assert_eq!(
            doc["constraints"].as_array().unwrap().len(),
            crate::params::CONSTRAINTS.len()
        );
        assert_eq!(describe(), doc);
        assert!(
            Options::parse([OsString::from("--describe")])
                .unwrap()
                .describe
        );
        for args in [
            vec![OsString::from("--describe"), OsString::from("--crates")],
            vec![OsString::from("--describe"), OsString::from("--describe")],
            vec![
                OsString::from("--describe"),
                OsString::from("--tap"),
                OsString::from("x"),
            ],
            vec![
                OsString::from("--tap"),
                OsString::from("x"),
                OsString::from("--tap"),
                OsString::from("y"),
            ],
            vec![
                OsString::from("--wait"),
                OsString::from("--tap"),
                OsString::from("x"),
            ],
            vec![
                OsString::from("--tap"),
                OsString::from("x"),
                OsString::from("--exchange-audit"),
                OsString::from("out.json"),
            ],
            vec![
                OsString::from("--exchange-audit"),
                OsString::from("out.json"),
                OsString::from("--tap"),
                OsString::from("x"),
            ],
            vec![
                OsString::from("--tap"),
                OsString::from("x"),
                OsString::from("--inspect"),
                OsString::from("MTNK"),
            ],
            vec![
                OsString::from("--inspect"),
                OsString::from("MTNK"),
                OsString::from("--tap"),
                OsString::from("x"),
            ],
        ] {
            assert!(Options::parse(args).is_err());
        }
        let o = Options::parse([OsString::from("--tap"), OsString::from("rec")]).unwrap();
        assert_eq!(o.tap.as_deref(), Some(std::path::Path::new("rec")));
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

    #[test]
    fn learn_log_director_flags_and_module_trace() {
        assert!(MODULES.len() <= 64 * ModuleMask::default().len());
        let o = Options::parse(
            "--learn-log out.jsonl --director-tau 100000 --director-seed 9876543210"
                .split(' ')
                .map(OsString::from),
        )
        .unwrap();
        assert_eq!(
            o.learn_log.as_deref(),
            Some(std::path::Path::new("out.jsonl"))
        );
        assert_eq!(o.policy.director_tau, 100_000);
        assert_eq!(o.policy.director_seed, 9_876_543_210);

        let def = Options::parse([]).unwrap();
        assert_eq!(def.learn_log, None);
        assert_eq!(def.policy.director_tau, 0);
        assert_eq!(def.policy.director_seed, 0);

        for bad_args in [
            "--response-from -1",
            "--response-from 4294967296",
            "--response-from 20 --response-from 30",
            "--director-tau 100001",
            "--director-tau -1",
            "--director-tau abc",
            "--director-tau 10 --director-tau 20",
            "--director-seed -1",
            "--director-seed abc",
            "--director-seed 1 --director-seed 2",
            "--learn-log a --learn-log b",
            "--learn-log a --describe",
            "--learn-log a --wait",
            "--learn-log a --exchange-audit out.json",
            "--learn-log a --inspect MTNK",
        ] {
            assert!(
                Options::parse(bad_args.split(' ').map(OsString::from)).is_err(),
                "{bad_args}"
            );
        }

        // Module trace starts inactive and yields zeroes if finished before starting.
        assert_eq!(finish_module_trace(), ModuleMask::default());
        let mut knobs = Overrides::default();
        knobs.ablate("fronts").unwrap();
        assert_eq!(knobs.disabled_modules(), vec!["fronts"]);

        // Inactive trace records nothing.
        assert!(knobs.on("memory"));
        assert_eq!(finish_module_trace(), ModuleMask::default());

        // Active trace records enabled module consults and ignores disabled ones.
        start_module_trace();
        assert!(knobs.on("mind"));
        assert!(knobs.on("opening-mcv"));
        assert!(!knobs.on("fronts"));
        let mask = finish_module_trace();
        let mind_idx = MODULES.iter().position(|&m| m == "mind").unwrap();
        let mcv_idx = MODULES.iter().position(|&m| m == "opening-mcv").unwrap();
        let fronts_idx = MODULES.iter().position(|&m| m == "fronts").unwrap();
        assert_ne!(mask[mind_idx / 64] & (1_u64 << (mind_idx % 64)), 0);
        assert_ne!(mask[mcv_idx / 64] & (1_u64 << (mcv_idx % 64)), 0);
        assert_eq!(mask[fronts_idx / 64] & (1_u64 << (fronts_idx % 64)), 0);

        // Finished trace is inactive again.
        assert!(knobs.on("economy"));
        assert_eq!(finish_module_trace(), ModuleMask::default());
    }
}
