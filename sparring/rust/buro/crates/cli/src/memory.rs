//! Owner-scoped contact memory. Only a current, visible alias may authorize an order.
//! All inferred quantities are replacement-value or production scenarios, never balances.
use crate::{
    economy::*,
    geography::Geography,
    options::Policy,
    rules::{Book, Kind, Role, Stats},
    strategic::{Intel, Target, building, point, price, threat},
    world::*,
};
use buro_search::SCALE;
use std::collections::{BTreeMap, BTreeSet};
mod association;
mod behavior;
mod deployment;
mod doubt;
mod forecast;
mod tempo;
use association::Trail;
pub use behavior::Behavior;
pub use doubt::Doubt;
pub(crate) use doubt::tank;
pub(crate) use forecast::{Probe, Question, project as projected_after, straight as projected};
const LIMIT: usize = 512;

#[derive(Clone, Debug)]
pub struct Contact {
    pub trail: Trail,
    pub owner: String,
    pub code: String,
    pub cell: Cell,
    pub previous: Option<Cell>,
    pub seen: u32,
    pub first: u32,
    pub fixed: bool,
    pub quality: i32,
    pub health: i32,
    pub value: i32,
    pub category: String,
}
/// Neighbouring garrisons on a crowded map are often within the
/// twenty-cell warning circle even while defending a different base.
pub(crate) fn in_striking_distance(home: Cell, p: Cell, s: Stats) -> bool {
    let range = (s.primary.range.max(s.secondary.range) / SCALE + 2).clamp(8, 20);
    home.d(p) <= range * range
}
impl Contact {
    /// A building or a base unit that could still keep its house alive.
    pub(crate) fn short_game_site(&self, b: &Book) -> bool {
        b.base_unit(&self.code)
            || b.get(&self.code, &self.category, 0, None)
                .counts_as_building()
    }
    fn live(t: Target, frame: u32) -> Self {
        let o = t.object;
        Self {
            trail: Trail::fresh(t.center()),
            owner: text(o.raw, "owner").to_owned(),
            code: o.code.to_owned(),
            cell: t.center(),
            previous: None,
            seen: frame,
            first: frame,
            fixed: building(o) || t.stats.building,
            quality: 100,
            health: o.hp.unwrap_or(100),
            value: t.value,
            category: o.category.to_owned(),
        }
    }
    /// A house that was seen at the first frame.
    #[cfg(test)]
    pub(crate) fn house(code: &str, cell: Cell) -> Self {
        Self {
            trail: Trail::fresh(cell),
            owner: "foe".into(),
            code: code.into(),
            cell,
            previous: None,
            seen: 0,
            first: 0,
            fixed: true,
            quality: 100,
            health: 100,
            value: 0,
            category: "building".into(),
        }
    }
    pub fn heading(&self) -> Cell {
        let p = self.previous.unwrap_or(self.cell);
        Cell((self.cell.0 - p.0).signum(), (self.cell.1 - p.1).signum())
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum Strategy {
    #[default]
    Unknown,
    Rush,
    Expansion,
    Technology,
    Air,
    Superweapon,
    MassArmor,
}
#[derive(Default, Debug)]
pub struct Estimate {
    pub strategy: Strategy,
    pub assets: i64,
    pub field: i64,
    pub hidden: i64,
    pub workers: usize,
    pub income900: i64,
    pub factories: usize,
    pub grounds: usize,
    pub air: usize,
    pub foot: usize,
    /// Soldiers the rival still has, including those out of sight.
    pub crowd: usize,
    /// Positive net growth per 1024 frames, only after continuous inspection.
    pub recruits: Option<u32>,
    pub behavior: Behavior,
    pub(crate) sight: behavior::Sight,
    pub ground_guns: usize,
    pub ships: usize,
    pub guardians: usize,
    pub airfield: bool,
    pub(crate) yard_seen: bool,
    pub(crate) production_seen: bool,
    pub production900: i64,
    pub plausible_reserve: i64,
    pub pressure: i64,
    pub invested_tech: i64,
    pub observed_labs: usize,
    pub lab_eta: Option<u32>,
    pub(crate) labs_disabled: bool,
    pub capital: Option<Cell>,
    pub belief: buro_strategy::belief::BeliefSummary,
    /// Play style posterior, present under the `style-belief` module.
    pub style: Option<buro_strategy::style::StyleBelief>,
}
impl Estimate {
    /// Enemy income per 900 frames: posterior where available, never below
    /// the directly observed stream.
    pub fn income900_estimate(&self) -> i64 {
        self.belief.expected_income900.max(self.income900)
    }
    pub fn capacity900_estimate(&self) -> i64 {
        self.belief.expected_capacity900.max(self.production900)
    }
    /// Hidden army credit: posterior expectation with hypotheses, otherwise
    /// the conservative unseen-production reserve.
    pub fn hidden_estimate(&self) -> i64 {
        if self.belief.hypotheses.is_empty() {
            self.plausible_reserve
        } else {
            self.belief.expected_hidden_army
        }
    }
    pub fn cash_estimate(&self) -> i64 {
        if self.belief.hypotheses.is_empty() {
            self.plausible_reserve / 2
        } else {
            self.belief.expected_cash.max(0)
        }
    }
    /// Standalone forecast used when no posterior is available: widen the
    /// observed stream by one third to cover unseen production.
    pub fn forecast_income900(&self) -> i64 {
        if self.belief.hypotheses.is_empty() {
            self.income900 * 4 / 3
        } else {
            self.income900_estimate()
        }
    }
    pub fn forecast_capacity900(&self) -> i64 {
        if self.belief.hypotheses.is_empty() {
            self.production900 * 4 / 3
        } else {
            self.capacity900_estimate()
        }
    }
    pub fn forecast_hidden(&self) -> i64 {
        self.hidden_estimate() + self.hidden / 4
    }
}
#[derive(Default)]
pub struct Knowledge {
    /// Short-lived questions for observers. These never enter target memory.
    pub(crate) probes: Vec<Probe>,
    /// Earliest completion in a stock one-yard opening, not a contact.
    pub(crate) siege_eta: Option<u32>,
    pub links: crate::psychic::Links,
    pub provenance: crate::provenance::Report,
    pub linked: usize,
    pub converted: usize,
    pub ambiguous: usize,
    pub contacts: Vec<Contact>,
    pub enemies: BTreeMap<String, Estimate>,
    /// Every living rival, met or not.
    pub doubts: BTreeMap<String, Doubt>,
    pub suspicious: Vec<Cell>,
    pub hazards: Vec<Hazard>,
    /// Recently hidden detectors. Only operatives treat these as route exclusions.
    pub hidden_detectors: Vec<Hazard>,
    pub verified_empty: usize,
    pub regained: usize,
    pub stale_goal: Option<Cell>,
}
#[derive(Clone, Copy, Debug)]
pub struct Hazard {
    pub center: Cell,
    pub reach: i32,
    pub age: u32,
    pub visible: bool,
}
impl Hazard {
    pub fn contains(&self, p: Cell) -> bool {
        self.center.d(p) <= self.reach * self.reach
    }
    pub fn blocks(&self, from: Cell, to: Cell) -> bool {
        if self.contains(from) {
            // A destination on the far side is still an approach, even if
            // the final cell is farther away. Only permit outward motion.
            return (to.0 - from.0) * (self.center.0 - from.0)
                + (to.1 - from.1) * (self.center.1 - from.1)
                > 0
                || self.center.d(to) <= self.center.d(from);
        }
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let len = dx * dx + dy * dy;
        if len == 0 {
            return false;
        }
        let along = ((self.center.0 - from.0) * dx + (self.center.1 - from.1) * dy).clamp(0, len);
        // Fixed-point projection onto the segment. The one-cell margin is applied at construction.
        let x =
            i64::from(self.center.0 - from.0) * i64::from(len) - i64::from(dx) * i64::from(along);
        let y =
            i64::from(self.center.1 - from.1) * i64::from(len) - i64::from(dy) * i64::from(along);
        let r = i64::from(self.reach) * i64::from(len);
        x * x + y * y <= r * r
    }
}
impl Knowledge {
    /// A remembered field carrier can deter an excursion, but it cannot
    /// establish a present danger at the door of a particular barracks.
    pub(crate) fn remembers_radiation_infantry(&self, book: &Book) -> bool {
        self.contacts.iter().any(|c| {
            c.category == "infantry" && book.get(&c.code, "infantry", 0, None).deploys_radiation()
        })
    }

    /// The one live rival confirmed both in memory and on the public roster.
    pub(crate) fn rival(&self, w: &World) -> Option<(&str, &Estimate)> {
        let mut enemies = self.enemies.iter();
        let (name, estimate) = enemies.next()?;
        (enemies.next().is_none() && sole_rival(list(w.view, "players"), name))
            .then_some((name, estimate))
    }
    pub(crate) fn primary_entry(&self) -> Option<(&str, &Estimate)> {
        self.enemies
            .iter()
            .max_by_key(|(_, x)| x.pressure + x.field + x.assets / 5)
            .map(|(owner, estimate)| (owner.as_str(), estimate))
    }
    pub fn primary(&self) -> Option<&Estimate> {
        self.primary_entry().map(|(_, estimate)| estimate)
    }
    pub fn avoid(&self, a: Cell, b: Cell) -> bool {
        self.hazards.iter().any(|h| h.blocks(a, b))
    }
    pub fn tech_threat(&self, owner: &str, now: u32, horizon: u32, belief_bps: u32) -> bool {
        self.enemies.get(owner).is_some_and(|e| {
            e.observed_labs > 0
                || !e.labs_disabled
                    && (e.belief.inferred_tech_bps >= belief_bps
                        || e.lab_eta
                            .is_some_and(|eta| eta <= now.saturating_add(horizon)))
        })
    }

    fn predict_tech(&mut self, frame: u32, book: &Book, roster: &[serde_json::Value]) {
        use crate::knowledge::{Country, yard_links_for};
        let labs = book.codes_of_kind(Kind::Lab);
        let disabled = !labs.is_empty()
            && labs
                .iter()
                .all(|code| book.level_access(code) == Some(false));
        for (owner, p) in &mut self.enemies {
            p.labs_disabled = disabled;
            if p.observed_labs > 0 {
                p.lab_eta = Some(frame);
                continue;
            }
            let yard = roster
                .iter()
                .find(|v| text(v, "name") == owner)
                .and_then(Country::rival)
                .and_then(Country::faction)
                .map(yard_links_for);
            // Prefer a quoted building from the owner's tree. Without a
            // match use the earliest legal public alternative. An existing
            // captured factory still supplies capacity to this estimate.
            let quote = |kind: Kind, preferred: Option<&str>| {
                book.codes_of_kind(kind)
                    .iter()
                    .filter_map(|code| {
                        if book.level_access(code) == Some(false) {
                            return None;
                        }
                        let s = book.get(code, "building", 0, None);
                        (s.cost_known && s.price > 0).then(|| {
                            (
                                (
                                    Some(code.as_str()) != preferred,
                                    book.duration(s, 1).unwrap_or(900),
                                    s.price,
                                ),
                                s,
                            )
                        })
                    })
                    .min_by_key(|x| x.0)
                    .map(|x| x.1)
            };
            let Some(lab) = quote(Kind::Lab, yard.map(|y| y.lab)) else {
                p.lab_eta = None;
                continue;
            };
            let mut cost = i64::from(lab.price);
            let mut frames =
                i64::from(book.duration(lab, 1).unwrap_or(900)) + i64::from(book.builds);
            if p.factories == 0
                && let Some(stats) = quote(Kind::Factory, yard.map(|y| y.factory))
            {
                cost += i64::from(stats.price);
                frames += i64::from(book.duration(stats, 1).unwrap_or(900));
            }
            let cash = p.cash_estimate();
            let income = p.income900_estimate().max(300);
            let wait = (cost - cash).max(0) * 900 / income.max(300);
            let eta = wait.saturating_add(frames).clamp(0, 100000) as u32;
            p.lab_eta = Some(frame.saturating_add(eta));
        }
    }

    pub fn diagnostic(&self) -> serde_json::Value {
        let owners=self.enemies.iter().map(|(name,e)|serde_json::json!({
            "owner":name,"strategy":format!("{:?}",e.strategy),"assets":e.assets,"field":e.field,
            "hidden":e.hidden,"workers":e.workers,"factories":e.factories,"income900":e.income900,
            "capacity900":e.production900,"unseenReserve":e.plausible_reserve,"local":e.pressure,"tech":e.invested_tech,
            "behavior":e.sight.diagnostic(e.behavior),
            "labEta":e.lab_eta,"labsDisabled":e.labs_disabled,"recruits1024":e.recruits,"groundGuns":e.ground_guns,
            "air":e.air,"armor":e.grounds,"foot":e.foot,"crowd":e.crowd,
            "beliefTier":format!("{:?}",e.belief.dominant_tier),
            "beliefFunding":format!("{:?}",e.belief.dominant_funding),
            "beliefPosture":format!("{:?}",e.belief.dominant_posture),
            "style":e.style.as_ref().map(|s| serde_json::json!([format!("{:?}",s.best()),s.odds(s.best())])),
            "beliefHidden":e.belief.expected_hidden_army,
            "beliefP90Hidden":e.belief.p90_hidden_army,
            "beliefEconomyScale":e.belief.economy_scale_bps,
            "beliefEntropy":e.belief.entropy_bps
        })).collect::<Vec<_>>();
        serde_json::json!({"owners":owners,"contacts":self.contacts.len(),"conversions":self.converted,"retired":self.verified_empty,
          "siegeEta":self.siege_eta,
          "probes":self.probes.iter().map(|p|(p.at.0,p.at.1,p.question.name(),p.priority)).collect::<Vec<_>>(),
          "linked":self.linked,"ambiguous":self.ambiguous,"reacquired":self.regained,"treeChanges":self.suspicious.len(),
          "ambush":self.hazards.iter().map(|h|(h.center.0,h.center.1,h.reach,h.age,h.visible)).collect::<Vec<_>>()})
    }
}

/// Posterior from which a style changes the plan, in basis points.
pub const STYLE_SURE: i32 = 6_000;

#[derive(Default)]
pub struct Memory {
    last: Vec<Contact>,
    filters: BTreeMap<String, buro_strategy::belief::BeliefFilter>,
    styles: BTreeMap<String, buro_strategy::style::StyleBelief>,
    tempos: BTreeMap<String, tempo::Tempo>,
    watches: BTreeMap<String, behavior::Watch>,
    crowds: BTreeMap<String, crate::headcount::Headcount>,
    doubts: doubt::Doubts,
    last_frame: u32,
}

fn lifetime(c: &Contact, s: Stats) -> u32 {
    if c.fixed {
        7200
    } else if s.disguised_still {
        448
    } else if s.air {
        144
    } else if s.speed > 22 {
        240
    } else {
        480
    }
}
pub(crate) fn mineral_yield(s: Stats, c: &Contact, b: &Book, g: &Geography) -> i64 {
    let size = s.storage.clamp(1, 100);
    let travel = g
        .atlas
        .fields
        .iter()
        .map(|f| point(f.pos).distance(point(c.cell)) / s.speed.max(1))
        .min()
        .unwrap_or(150)
        .max(48);
    let time = size * b.gather.max(1) + 2 * travel + 96;
    i64::from(size) * i64::from(b.ore) * 900 / i64::from(time.max(1))
}

/// The public roster identifies allies through their units. Older inputs
/// may instead give the names directly.
fn ally_owners(view: &serde_json::Value) -> impl Iterator<Item = &str> {
    list(view, "allies")
        .iter()
        .filter_map(|a| a.as_str().or_else(|| a["owner"].as_str()))
}

impl Memory {
    pub fn observe(&mut self, w: &World, g: &Geography, b: &Book, i: &mut Intel, policy: Policy) {
        let mut k = Knowledge::default();
        let now = w.frame;
        if !policy.knobs.on("memory") {
            self.last.clear();
            self.filters.clear();
            self.styles.clear();
            self.tempos.clear();
            self.watches.clear();
        }
        let remember = policy.knobs.on("memory") && policy.knobs.on("crowd-memory");
        if !remember {
            self.crowds.clear();
        }
        let players = list(w.view, "players");
        let inactive = players
            .iter()
            .filter(|p| p["defeated"] == true || p["own"] == true)
            .map(|p| text(p, "name"))
            .chain(ally_owners(w.view))
            .filter(|name| !name.is_empty())
            .collect::<BTreeSet<_>>();
        for name in &inactive {
            self.crowds.remove(*name);
            self.filters.remove(*name);
            self.styles.remove(*name);
            self.tempos.remove(*name);
            self.watches.remove(*name);
        }
        let mut used = if policy.knobs.on("association") {
            association::associate(&self.last, i, &mut k, now)
        } else {
            association::nearest(&self.last, i, &mut k, now)
        };
        if policy.knobs.on("association") {
            k.converted = deployment::reconcile(&self.last, &k.contacts, &mut used, now, b, policy);
        }
        let shown = k.contacts.len();
        let complete = w.hostile.len() < 128;
        // A gap or a saturated view can hide a live unit even in the
        // interior of the previous field of view.
        let continuous = complete && (1..=16).contains(&now.saturating_sub(self.last_frame));
        let mut destroyed_by_owner: BTreeMap<String, i64> = BTreeMap::new();
        let mut fallen: BTreeMap<String, usize> = BTreeMap::new();
        let mut wrecks: BTreeMap<String, usize> = BTreeMap::new();
        let mut downed: BTreeMap<String, usize> = BTreeMap::new();
        let mut sunk: BTreeMap<String, usize> = BTreeMap::new();
        for (j, p) in self.last.iter().enumerate() {
            if used.contains(&j) || inactive.contains(p.owner.as_str()) || k.contacts.len() == LIMIT
            {
                continue;
            }
            let stats = b.get(&p.code, &p.category, 0, None);
            let age = now.saturating_sub(p.seen);
            let max = lifetime(p, stats);
            if age >= max {
                continue;
            }
            // A sampled empty anchor is negative evidence for a fixed object.
            // A visible tile by itself cannot disprove a disguised or mobile contact.
            if p.fixed
                && (w.bases.iter().any(|o| o.pos == p.cell)
                    || w.targets.values().any(|o| o.pos == p.cell && building(*o))
                    || g.visible(p.cell) && complete && w.samples().any(|(at, _)| at == p.cell))
            {
                k.verified_empty += 1;
                *destroyed_by_owner.entry(p.owner.clone()).or_default() +=
                    i64::from(p.value.max(0));
                continue;
            }
            if !p.fixed
                && k.contacts[..shown]
                    .iter()
                    .any(|c| c.code == p.code && c.owner == p.owner && p.cell.d(c.cell) <= 4)
            {
                continue;
            }
            if !p.fixed && g.visible(p.cell) && !stats.disguised_still {
                // Whoever stood at the edge of the sight may just have left it.
                let inside = (-2..=2)
                    .flat_map(|x| (-2..=2).map(move |y| (x, y)))
                    .all(|(x, y)| g.visible(Cell(p.cell.0 + x, p.cell.1 + y)));
                // The contact stays in memory for a while, but it dies once.
                let audit = policy.knobs.on("loss-audit");
                let watched = !audit || continuous && died(p.seen, self.last_frame, inside);
                if watched {
                    *destroyed_by_owner.entry(p.owner.clone()).or_default() +=
                        i64::from(p.value.max(0)) * i64::from(p.health.clamp(0, 100)) / 100;
                }
                if p.category == "infantry" && !stats.air && inside && watched {
                    *fallen.entry(p.owner.clone()).or_default() += 1;
                }
                if inside && watched && tank(p, b) {
                    *wrecks.entry(p.owner.clone()).or_default() += 1;
                }
                if inside && watched && doubt::ship(p, b) {
                    *downed.entry(p.owner.clone()).or_default() += 1;
                }
                if inside && watched && doubt::siege(p) {
                    *sunk.entry(p.owner.clone()).or_default() += 1;
                }
            }
            let mut old = p.clone();
            old.quality = (100 - (age * 100 / max) as i32).clamp(1, 99);
            k.contacts.push(old);
        }
        if policy.knobs.on("security") {
            if let Some(furniture) = &g.atlas.furniture {
                for (p, v) in w.samples() {
                    let key = v.object.as_str();
                    if g.visible(p)
                        && b.disguises.iter().any(|k| k == key)
                        && furniture.get(&p).is_none_or(|k| k != key)
                    {
                        k.suspicious.push(p);
                    }
                }
            }
            // No tree mismatch can become an enemy. Only a prior enemy contact can.
            for c in &k.contacts {
                let s = b.get(&c.code, &c.category, 0, None);
                if !s.disguised_still || c.fixed {
                    continue;
                }
                let elite = b.get(&c.code, &c.category, 3, None);
                let reach = (s.primary.range.max(elite.primary.range) + SCALE - 1) / SCALE + 1;
                k.hazards.push(Hazard {
                    center: c.cell,
                    reach: reach.clamp(1, 65),
                    age: now.saturating_sub(c.seen),
                    visible: c.quality == 100,
                });
            }
        }
        k.stale_goal = k
            .contacts
            .iter()
            .filter(|c| c.fixed && c.quality < 100 && c.quality >= 30)
            .max_by_key(|c| c.value * c.quality)
            .map(|c| c.cell);
        if policy.maritime() && policy.knobs.on("sea-roof") {
            k.siege_eta = forecast::naval_deadline(w, b);
        }
        if policy.knobs.on("opponent") {
            k.infer(w, g, b, policy.knobs.on("camera-plane"));
            self.tempos.retain(|name, _| k.enemies.contains_key(name));
            self.watches.retain(|name, _| k.enemies.contains_key(name));
            for (owner, est) in &mut k.enemies {
                est.crowd = if remember && !owner.is_empty() && !inactive.contains(owner.as_str()) {
                    let gone = fallen.get(owner).copied().unwrap_or(0);
                    let count = self.crowds.entry(owner.clone()).or_default();
                    // Only live infantry can set a floor. The asset ledger
                    // still contains contacts lost on this very step.
                    count.update(now, est.crowd, gone)
                } else {
                    est.foot
                };
                if policy.knobs.on("adaptive-opponent") {
                    if !owner.is_empty() && !inactive.contains(owner.as_str()) {
                        est.behavior = self.watches.entry(owner.clone()).or_default().sample(
                            now,
                            &mut est.sight,
                            complete,
                        );
                    }
                    let watched = est.capital.filter(|_| est.yard_seen && est.production_seen);
                    est.recruits = self.tempos.entry(owner.clone()).or_default().sample(
                        now,
                        watched,
                        est.crowd.max(est.foot),
                    );
                }
            }
            if policy.knobs.on("bayesian-intel") {
                self.update_beliefs(w, g, &mut k, &destroyed_by_owner, b, policy);
            }
            k.predict_tech(now, b, players);
            if policy.knobs.on("defogger") && policy.knobs.on("memory") {
                k.probes = forecast::questions(&k, w, g, b, policy);
            }
            // Individual tracks expire long before a formation fades. Give
            // a known, living rival its count only, after all contact-based
            // predictions. Never synthesize a site or a new sighting.
            self.crowds.retain(|owner, count| {
                if k.enemies.contains_key(owner) {
                    return true;
                }
                let crowd = count.update(now, 0, 0);
                if crowd == 0
                    || !players
                        .iter()
                        .any(|p| p["own"] == false && text(p, "name") == owner)
                {
                    return false;
                }
                k.enemies.insert(
                    owner.clone(),
                    Estimate {
                        crowd,
                        ..Default::default()
                    },
                );
                true
            });
            if policy.knobs.on("armor-prior") {
                let config = doubt::config(&policy.knobs);
                let losses = doubt::Losses {
                    value: destroyed_by_owner,
                    tanks: wrecks,
                    ships: downed,
                    sieges: sunk,
                };
                k.doubts = self.doubts.update(w, g, &k, b, &losses, config);
            }
        }
        self.last_frame = now;
        self.last = k.contacts.clone();
        i.knowledge = k;
    }

    fn update_beliefs(
        &mut self,
        w: &World,
        g: &Geography,
        k: &mut Knowledge,
        destroyed_by_owner: &BTreeMap<String, i64>,
        b: &Book,
        policy: Policy,
    ) {
        use buro_strategy::belief::{BeliefFilter, Observation, SCALE_BPS};
        use buro_strategy::style::{Sighting, Style};
        let config = belief_config(&policy.knobs);
        let dt = w.frame.saturating_sub(self.last_frame);
        let checkpoints: Vec<Cell> = g
            .atlas
            .objectives
            .iter()
            .chain(g.atlas.opposite.iter())
            .chain(g.atlas.fields.iter().map(|f| &f.pos))
            .copied()
            .collect();
        let total_pts = checkpoints.len().max(1);
        let seen_pts = checkpoints
            .iter()
            .filter(|&&pt| g.visible(pt) || g.age(pt, w.frame).is_some_and(|age| age <= 900))
            .count();
        let global_coverage_bps = ((seen_pts * usize::from(SCALE_BPS as u16)) / total_pts) as u32;

        let mut supers_by_owner: BTreeMap<&str, usize> = BTreeMap::new();
        let mut hidden_bldg_by_owner: BTreeMap<&str, i64> = BTreeMap::new();
        let mut guns_by_owner: BTreeMap<&str, usize> = BTreeMap::new();
        for c in &k.contacts {
            if c.fixed {
                if b.get(&c.code, &c.category, 0, None).primary.base > 0 {
                    *guns_by_owner.entry(&c.owner).or_default() += 1;
                }
                if b.kind(&c.code) == Kind::Superweapon {
                    *supers_by_owner.entry(&c.owner).or_default() += 1;
                }
                if c.quality < 100 {
                    *hidden_bldg_by_owner.entry(&c.owner).or_default() += i64::from(c.value.max(0));
                }
            }
        }

        for (owner, est) in &mut k.enemies {
            let is_computer = list(w.view, "players")
                .iter()
                .any(|v| text(v, "name") == owner && v["human"] == false);
            let base_seen_recently = est
                .capital
                .or(g.atlas.opposite)
                .is_some_and(|c| g.visible(c) || g.age(c, w.frame).is_some_and(|age| age <= 900));
            let observed_buildings = (est.assets - est.field - est.hidden).max(0);
            let obs = Observation {
                frame: w.frame,
                dt,
                observed_buildings,
                observed_tech: est.invested_tech,
                observed_field: est.field,
                observed_pressure: est.pressure,
                observed_foot: est.foot,
                observed_factories: est.factories,
                observed_workers: est.workers,
                observed_labs: est.observed_labs,
                observed_air: est.air,
                observed_supers: supers_by_owner.get(owner.as_str()).copied().unwrap_or(0),
                raw_income900: est.income900,
                raw_production900: est.production900,
                destroyed_value_delta: destroyed_by_owner.get(owner).copied().unwrap_or(0),
                hidden_building_value: hidden_bldg_by_owner
                    .get(owner.as_str())
                    .copied()
                    .unwrap_or(0),
                scout_coverage_bps: if base_seen_recently {
                    global_coverage_bps.max(5_000)
                } else {
                    global_coverage_bps
                },
                base_seen_recently,
                is_computer,
            };
            let filter = self
                .filters
                .entry(owner.clone())
                .or_insert_with(|| BeliefFilter::with_config(is_computer, config));
            est.belief = filter.update(&obs);
            if policy.knobs.on("style-belief") {
                let style = self.styles.entry(owner.clone()).or_default();
                style.update(&Sighting {
                    frame: w.frame,
                    foot: est.foot,
                    armor: est.grounds,
                    air: est.air,
                    workers: est.workers,
                    labs: est.observed_labs,
                    guns: guns_by_owner.get(owner.as_str()).copied().unwrap_or(0),
                    inspected: base_seen_recently,
                    mustered: policy.knobs.on("specialist-insurance"),
                });
                est.style = Some(style.clone());
                if style.odds(Style::Flood) >= STYLE_SURE && est.strategy != Strategy::Superweapon {
                    est.strategy = Strategy::Rush;
                }
            } else if est.belief.dominant_posture == buro_strategy::belief::Posture::EarlyRush
                && est.belief.inferred_aggression_bps >= 6_000
                && w.frame <= config.early_rush_frame
                && !matches!(
                    est.strategy,
                    Strategy::Air | Strategy::Technology | Strategy::Superweapon
                )
            {
                est.strategy = Strategy::Rush;
            }
        }
    }
}

fn belief_config(knobs: &crate::options::Overrides) -> buro_strategy::belief::BeliefConfig {
    use crate::params::P;
    let v = |p: P| i64::from(knobs.get(p));
    let count = |p: P| knobs.get(p).max(0) as usize;
    let frame = |p: P| knobs.get(p).max(0) as u32;
    let pct = |p: P| knobs.get(p).clamp(0, 100) as u32;
    buro_strategy::belief::BeliefConfig {
        w_lab: v(P::BeliefWeightLab),
        w_super: v(P::BeliefWeightSuper),
        w_tech_value: v(P::BeliefWeightTechValue),
        w_boom: v(P::BeliefWeightBoom),
        w_mass: v(P::BeliefWeightMass),
        w_rush: v(P::BeliefWeightRush),
        w_tech_absent: v(P::BeliefWeightTechAbsent),
        w_boom_absent: v(P::BeliefWeightBoomAbsent),
        w_rush_absent: v(P::BeliefWeightRushAbsent),
        w_mass_absent: v(P::BeliefWeightMassAbsent),
        w_rush_conflict: v(P::BeliefWeightRushConflict),
        tech_value_threshold: v(P::BeliefTechValueThreshold),
        boom_workers: count(P::BeliefBoomWorkers),
        early_rush_frame: frame(P::BeliefRushFrame),
        early_rush_pressure: v(P::BeliefRushPressure),
        early_rush_field: v(P::BeliefRushField),
        early_rush_foot: count(P::BeliefRushFoot),
        default_income900: v(P::BeliefDefaultIncome900),
        default_production_early900: v(P::BeliefDefaultProductionEarly900),
        default_production_late900: v(P::BeliefDefaultProductionLate900),
        production_split_frame: frame(P::BeliefProductionSplitFrame),
        coverage_dark_pct: pct(P::BeliefCoverageDarkPct),
        ..Default::default()
    }
}
impl Knowledge {
    fn infer(&mut self, w: &World, g: &Geography, b: &Book, strict: bool) {
        let mut industry: BTreeMap<(&str, &str), Vec<&Contact>> = BTreeMap::new();
        let mut supers = BTreeSet::new();
        let contested = w.multiple_rivals();
        for c in &self.contacts {
            let s = b.get(&c.code, &c.category, 0, None);
            let p = self.enemies.entry(c.owner.clone()).or_default();
            let full = i64::from(price(s));
            p.assets += full;
            if c.quality < 100 {
                p.hidden += full;
            }
            let name = c.code.as_str();
            let live = c.quality == 100 && c.seen == w.frame;
            if !c.fixed && s.naval {
                p.ships += 1;
            }
            if c.fixed {
                if b.kind(name) == Kind::ConYard {
                    p.capital = Some(c.cell);
                    p.yard_seen = c.seen == w.frame;
                }
                if c.seen == w.frame && matches!(b.kind(name), Kind::Barracks | Kind::Factory) {
                    p.production_seen = true;
                }
                let guarded =
                    s.primary.ground && s.primary.base > 0 || s.can_occupy && s.occupy_fire;
                if live {
                    p.sight.site(c.cell, b.kind(name), guarded);
                }
                if guarded {
                    p.ground_guns += 1;
                }
                p.airfield |= s.factory == "aircraft";
                if !s.factory.is_empty() {
                    industry.entry((&c.owner, s.factory)).or_default().push(c);
                    if s.factory == "vehicle" {
                        p.factories += 1;
                    }
                }
                if b.kind(name) == Kind::Lab {
                    p.observed_labs += 1;
                }
                if matches!(b.kind(name), Kind::Lab | Kind::Radar | Kind::Superweapon) {
                    p.invested_tech += full;
                }
                if b.kind(name) == Kind::Superweapon {
                    supers.insert(c.owner.clone());
                }
                if s.frequency > 0 {
                    p.income900 += i64::from(s.income) * 900 / i64::from(s.frequency)
                        * i64::from(c.quality)
                        / 100;
                }
                if b.mine_host(name) {
                    p.workers += 1;
                    p.income900 += i64::from(b.ore) * 18;
                }
            } else if b.has_role(name, Role::Miner) {
                if live {
                    p.sight.miners += 1;
                }
                p.workers += 1;
                p.income900 += mineral_yield(s, c, b, g) * i64::from(c.quality) / 100;
            } else if threat(s) > 0 || s.spy || s.engineer || s.demolition {
                if live {
                    p.sight.mobile(c, s, b.has_role(name, Role::Tank), w.home);
                }
                let field = full * i64::from(c.health.max(5)) / 100;
                p.field += field;
                let distance = w.home.d(c.cell);
                if distance <= 400
                    && (!contested
                        || in_striking_distance(w.home, c.cell, s)
                        || live && c.previous.is_some_and(|last| w.home.d(last) > distance))
                {
                    p.pressure += field;
                }
                if name == "GGI" {
                    p.guardians += 1;
                }
                if s.air {
                    p.air += usize::from(!strict || crate::economy::flak::raider(&s, true));
                } else if TANK.contains(&name) {
                    p.grounds += 1;
                } else if c.category == "infantry" {
                    p.foot += 1;
                    p.crowd += usize::from(live);
                }
            }
        }
        // A scenario derived from the lane and one representative legal archetype.
        // Command-driven seats share a lane. A computer house can operate
        // parallel building queues, subject to money, ownership and output access.
        for ((owner, lane), sites) in industry {
            let Some(p) = self.enemies.get_mut(owner) else {
                continue;
            };
            let Some(product) = crate::knowledge::factory_product(lane, sites[0].code.as_str())
            else {
                continue;
            };
            if !b.known(product) {
                continue;
            }
            let item = b.get(product, lane, 0, None);
            let Some(period) = b.duration(item, sites.len()) else {
                continue;
            };
            let computer = list(w.view, "players")
                .iter()
                .any(|v| text(v, "name") == owner && v["human"] == false);
            let lanes = if computer {
                sites.len().clamp(1, 16) as i64
            } else {
                1
            };
            let rate = i64::from(item.price) * lanes * 900 / i64::from(period.max(1));
            let covered = sites
                .iter()
                .map(|c| w.frame.saturating_sub(c.seen))
                .min()
                .unwrap_or(0)
                .min(2700);
            p.production900 += rate;
            p.plausible_reserve += rate * i64::from(covered) / 900;
        }
        for t in list(w.view, "enemySuperweaponTimers") {
            let name = text(t, "player");
            if !name.is_empty()
                && num(t, "displaySecondsRemaining").is_some_and(|x| x >= 0)
                && b.codes_of_kind(Kind::Superweapon)
                    .iter()
                    .any(|code| b.supports(code, text(t, "type")))
            {
                supers.insert(name.to_owned());
                self.enemies.entry(name.to_owned()).or_default();
            }
        }
        for (name, p) in &mut self.enemies {
            p.strategy = if supers.contains(name) {
                Strategy::Superweapon
            } else if w.frame < 8500 && p.pressure >= 700 {
                Strategy::Rush
            } else if p.air >= 2 {
                Strategy::Air
            } else if p.observed_labs > 0 {
                Strategy::Technology
            } else if p.grounds >= 4 || p.factories >= 2 {
                Strategy::MassArmor
            } else if p.workers >= 3 {
                Strategy::Expansion
            } else {
                Strategy::Unknown
            };
        }
    }
}

/// A mobile contact counts as destroyed in the one step in which it vanishes
/// although everything around it is in sight. Counting a contact that merely
/// walked away, step after step, once spent the rival's whole budget and left
/// the belief without any hidden army.
fn died(seen: u32, previous: u32, inside: bool) -> bool {
    inside && seen == previous
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn contact(code: &str, category: &str, fixed: bool, quality: i32, health: i32) -> Contact {
        Contact {
            trail: Trail::fresh(Cell(1, 1)),
            owner: "foe".to_owned(),
            code: code.to_owned(),
            cell: Cell(1, 1),
            previous: None,
            seen: 0,
            first: 0,
            fixed,
            quality,
            health,
            value: 0,
            category: category.to_owned(),
        }
    }

    #[test]
    fn a_contact_dies_once_and_only_in_plain_sight() {
        assert!(died(1_600, 1_600, true));
        assert!(!died(1_600, 1_616, true), "it was counted a step ago");
        assert!(!died(1_600, 1_600, false), "it may have walked away");
    }

    #[test]
    fn remembered_assets_are_booked_at_full_rules_price() {
        let v = json!({
            "tick": 0,
            "frame": 100,
            "rally": [5, 5],
            "units": [],
            "buildings": [],
            "actions": [],
            "enemies": [],
            "neutralBuildings": [],
            "production": [],
            "terrain": [],
        });
        let w = World::read(&v).unwrap();
        let g = Geography::default();
        let b = crate::rules::tests::compile(
            "[General]\nPrerequisiteTech=NATECH\n[BuildingTypes]\n3=NATECH\n[NATECH]\nCost=2000\n",
        );
        let mut k = Knowledge {
            contacts: vec![
                contact("APOC", "vehicle", false, 60, 50),
                contact("NATECH", "building", true, 50, 100),
            ],
            ..Default::default()
        };
        k.infer(&w, &g, &b, true);
        let e = &k.enemies["foe"];
        assert_eq!(e.assets, 1_750 + 2_000);
        assert_eq!(e.hidden, 1_750 + 2_000);
        assert_eq!(e.invested_tech, 2_000);
        assert_eq!(e.field, 1_750 * 50 / 100);
    }

    #[test]
    fn superweapon_timers_match_catalog_superweapon_codes_and_supports() {
        let mut v = json!({
            "tick": 0,
            "frame": 100,
            "rally": [5, 5],
            "units": [],
            "buildings": [],
            "actions": [],
            "enemies": [],
            "neutralBuildings": [],
            "production": [],
            "terrain": [],
            "enemySuperweaponTimers": [
                {"player": "alpha", "type": "NukeSpecial", "displaySecondsRemaining": 30},
                {"player": "beta", "type": "UnknownSpecial", "displaySecondsRemaining": 30}
            ]
        });
        let w = World::read(&v).unwrap();
        let g = Geography::default();
        let fallback = Book::default();
        let mut k = Knowledge::default();
        k.infer(&w, &g, &fallback, true);
        assert_eq!(k.enemies["alpha"].strategy, Strategy::Superweapon);
        assert!(!k.enemies.contains_key("beta"));

        let b = crate::rules::tests::compile(
            "[BuildingTypes]\n3=SUPERX\n[SUPERX]\nSuperWeapon=NukeSpecial\n",
        );
        let mut k = Knowledge::default();
        k.infer(&w, &g, &b, true);
        assert_eq!(k.enemies["alpha"].strategy, Strategy::Superweapon);
        assert!(!k.enemies.contains_key("beta"));

        v["enemySuperweaponTimers"][0]["type"] = json!("OtherSpecial");
        let w = World::read(&v).unwrap();
        let mut k = Knowledge::default();
        k.infer(&w, &g, &b, true);
        assert!(k.enemies.is_empty());
    }

    #[test]
    fn default_belief_parameters_match_strategy_defaults() {
        let config = belief_config(&crate::options::Overrides::default());
        assert_eq!(config, buro_strategy::belief::BeliefConfig::default());
    }

    #[test]
    fn tuned_belief_parameters_reach_the_filter_config() {
        let mut knobs = crate::options::Overrides::default();
        knobs.params.set("belief.weight_lab", 900).unwrap();
        knobs.params.set("belief.boom_workers", 5).unwrap();
        knobs.params.set("belief.rush_frame", 6000).unwrap();
        knobs.params.set("belief.default_income900", 750).unwrap();
        knobs.params.set("belief.coverage_dark_pct", 50).unwrap();
        let config = belief_config(&knobs);
        assert_eq!(config.w_lab, 900);
        assert_eq!(config.boom_workers, 5);
        assert_eq!(config.early_rush_frame, 6000);
        assert_eq!(config.default_income900, 750);
        assert_eq!(config.coverage_dark_pct, 50);
    }
}

#[cfg(test)]
mod tech_timing_tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn tech_threat_combines_eta_horizon_and_belief_probability() {
        let mut k = Knowledge::default();
        let mut e = Estimate {
            lab_eta: Some(10_000),
            ..Default::default()
        };
        e.belief.inferred_tech_bps = 5_000;
        k.enemies.insert("red".into(), e);
        assert!(!k.tech_threat("red", 4_800, 4_000, 6_500));
        assert!(k.tech_threat("red", 4_800, 5_400, 6_500));
        k.enemies.get_mut("red").unwrap().lab_eta = None;
        assert!(!k.tech_threat("red", 4_800, 5_400, 6_500));
        k.enemies.get_mut("red").unwrap().belief.inferred_tech_bps = 7_000;
        assert!(k.tech_threat("red", 4_800, 5_400, 6_500));
        assert!(!k.tech_threat("other", 4_800, 5_400, 6_500));
    }

    #[test]
    fn a_room_limit_retires_inferred_labs_but_own_purchase_rights_do_not() {
        let mut b = crate::rules::tests::compile(
            "[General]\nPrerequisiteTech=GATECH,NATECH\n[BuildingTypes]\n42=GATECH\n43=NATECH\n[GATECH]\nCost=500\nTechLevel=8\n[NATECH]\nCost=4500\nTechLevel=8",
        );
        let roster = serde_json::json!([{"name":"red","country":"Russians","own":false},{"name":"blue","country":"British","own":false}]);
        let mut k = Knowledge::default();
        for name in ["red", "blue"] {
            let mut e = Estimate {
                factories: 1,
                ..Default::default()
            };
            e.belief.inferred_tech_bps = 9900;
            k.enemies.insert(name.into(), e);
        }
        let players = roster.as_array().unwrap();
        b.tech
            .insert("NATECH", &serde_json::json!({"access":"banned"}))
            .unwrap();
        k.predict_tech(3000, &b, players);
        assert!(!b.permitted("NATECH"));
        assert!(k.enemies["red"].lab_eta.unwrap() > k.enemies["blue"].lab_eta.unwrap());
        assert!(k.tech_threat("red", 3000, 0, 8000));
        for code in ["GATECH", "NATECH"] {
            b.tech
                .insert(code, &serde_json::json!({"techLevel":11}))
                .unwrap();
        }
        k.predict_tech(3016, &b, players);
        assert!(k.enemies.values().all(|e| e.lab_eta.is_none()));
        assert!(!k.tech_threat("red", 3016, 2000, 8000));
        k.enemies.get_mut("red").unwrap().observed_labs = 1;
        k.predict_tech(3032, &b, players);
        assert!(k.tech_threat("red", 3032, 0, 8000));
        assert!(!k.tech_threat("blue", 3032, 0, 8000));
        b.tech
            .options(&serde_json::json!({"currentOptions":{"techLevel":11}}))
            .unwrap();
        k.predict_tech(3048, &b, players);
        assert!(k.tech_threat("blue", 3048, 0, 8000));
    }

    #[test]
    fn predicted_lab_eta_is_sooner_with_higher_income_and_immediate_when_seen() {
        let book = crate::rules::tests::compile(
            "[General]\nPrerequisiteTech=GATECH\n[BuildingTypes]\n4=GACNST\n5=GAWEAP\n6=GATECH\n[GACNST]\nConstructionYard=yes\n[GAWEAP]\nFactory=UnitType\nCost=2000\n[GATECH]\nCost=2000\nStrength=1000\nArmor=wood\n",
        );
        let mut k = Knowledge::default();
        k.enemies.insert(
            "slow".into(),
            Estimate {
                factories: 1,
                income900: 400,
                belief: buro_strategy::belief::BeliefSummary {
                    expected_cash: 0,
                    expected_income900: 400,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        k.enemies.insert(
            "fast".into(),
            Estimate {
                factories: 1,
                income900: 4_000,
                belief: buro_strategy::belief::BeliefSummary {
                    expected_cash: 0,
                    expected_income900: 4_000,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        k.enemies.insert(
            "seen".into(),
            Estimate {
                observed_labs: 1,
                ..Default::default()
            },
        );
        k.predict_tech(4_800, &book, &[]);
        let slow = k.enemies["slow"].lab_eta.unwrap();
        let fast = k.enemies["fast"].lab_eta.unwrap();
        assert!(fast < slow, "fast={fast} slow={slow}");
        assert_eq!(k.enemies["seen"].lab_eta, Some(4_800));
        assert!(slow > 4_800);
    }

    #[test]
    fn posterior_estimates_floors_and_preposterior_fallbacks() {
        let observed = Estimate {
            income900: 900,
            production900: 1_200,
            plausible_reserve: 3_000,
            hidden: 400,
            ..Default::default()
        };
        assert_eq!(observed.income900_estimate(), 900);
        assert_eq!(observed.capacity900_estimate(), 1_200);
        assert_eq!(observed.hidden_estimate(), 3_000);
        assert_eq!(observed.cash_estimate(), 1_500);
        assert_eq!(observed.forecast_income900(), 1_200);
        assert_eq!(observed.forecast_capacity900(), 1_600);
        assert_eq!(observed.forecast_hidden(), 3_000 + 100);
        let posterior = Estimate {
            income900: 900,
            production900: 1_200,
            plausible_reserve: 3_000,
            hidden: 400,
            belief: buro_strategy::belief::BeliefSummary {
                hypotheses: vec![Default::default()],
                expected_hidden_army: 2_200,
                expected_income900: 1_100,
                expected_capacity900: 1_000,
                expected_cash: 800,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(posterior.income900_estimate(), 1_100);
        assert_eq!(posterior.capacity900_estimate(), 1_200);
        assert_eq!(posterior.hidden_estimate(), 2_200);
        assert_eq!(posterior.cash_estimate(), 800);
        assert_eq!(posterior.forecast_hidden(), 2_200 + 100);
    }

    fn soldiers(frame: u32, foot: usize) -> Value {
        let enemies = (0..foot)
            .map(|i| {
                json!({"id":format!("e{i}"),"type":"E2","category":"infantry",
                "x":100 + i % 8,"y":100 + i / 8,"owner":"foe","health":100})
            })
            .collect::<Vec<_>>();
        json!({"tick":frame / 16,"frame":frame,"rally":[10,10],"units":[],
            "buildings":[{"id":"y","type":"NACNST","category":"building","x":5,"y":5,"health":100}],
            "enemies":enemies,"neutralBuildings":[],"actions":[],"production":[],"terrain":[],
            "exploredTerrain":[],"maxOrdersPerStep":64,
            "economy":{"credits":5000,"powerOutput":100,"powerDrain":20}})
    }

    fn observer(policy: Policy) -> impl FnMut(&Value) -> Knowledge {
        let b = crate::rules::tests::compile(
            "[BuildingTypes]\n1=NACNST\n[NACNST]\nConstructionYard=yes\nCost=3000\nStrength=1000\n[InfantryTypes]\n1=E2\n[E2]\nCost=100\nStrength=125\nSpeed=4\nPrimary=Gun\n[Gun]\nDamage=15\nROF=25\nRange=4\nWarhead=SA\n[SA]\nVerses=100%,80%,80%,50%,25%,25%,75%,50%,25%,100%,100%",
        );
        let mut memory = Memory::default();
        let mut g = Geography::default();
        move |v| {
            let w = World::read(v).unwrap();
            g.update(&w);
            let mut i = Intel::read(&w, &b, policy);
            memory.observe(&w, &g, &b, &mut i, policy);
            i.knowledge
        }
    }

    fn patrol(frame: u32, foot: usize) -> Value {
        let mut v = soldiers(frame, foot);
        v["players"] = json!([{"name":"foe","own":false,"defeated":false,"country":"French"}]);
        v
    }

    #[test]
    fn fading_infantry_need_neither_a_building_nor_a_target_alias() {
        let mut see = observer(Policy::default());
        assert_eq!(see(&patrol(16, 20)).enemies["foe"].crowd, 20);
        let lost = see(&patrol(496, 0));
        assert!(lost.contacts.is_empty());
        let e = &lost.enemies["foe"];
        assert_eq!(e.crowd, 18, "20 soldiers after 480 of the 6000 fade frames");
        assert_eq!(lost.doubts["foe"].crowd, 18);
        assert_eq!((e.foot, e.field, e.assets, e.pressure), (0, 0, 0, 0));
        assert_eq!((e.capital, e.recruits, lost.stale_goal), (None, None, None));
        assert_eq!(see(&patrol(512, 4)).enemies["foe"].crowd, 18, "no addition");
        assert_eq!(see(&patrol(528, 21)).enemies["foe"].crowd, 21);
        let faded = see(&patrol(6528, 0));
        assert!(!faded.enemies.contains_key("foe"));
        assert_eq!(faded.doubts["foe"].crowd, 0);

        let off = crate::options::Options::parse(["--ablate", "crowd-memory"].map(Into::into))
            .unwrap()
            .policy;
        let mut see = observer(off);
        see(&patrol(16, 20));
        assert!(!see(&patrol(496, 0)).enemies.contains_key("foe"));
    }

    #[test]
    fn a_watched_loss_is_not_undone_by_the_previous_asset_ledger() {
        for (frame, rows, others, expected) in [
            (32, 5, 0, 0),
            (32, 4, 0, 3),
            (176, 5, 0, 3),
            (32, 5, 128, 3),
        ] {
            let mut see = observer(Policy::default());
            see(&patrol(16, 3));
            let mut v = patrol(frame, 0);
            if others > 0 {
                v["enemies"] = soldiers(frame, others)["enemies"].take();
                for obj in v["enemies"].as_array_mut().unwrap() {
                    obj["owner"] = json!("another");
                }
            }
            v["exploredTerrain"] = json!(
                (98..98 + rows)
                    .map(|y| json!({"x":98,"y":y,"cells":"ggggggg"}))
                    .collect::<Vec<_>>()
            );
            let k = see(&v);
            let e = &k.enemies["foe"];
            assert_eq!(e.foot, 3, "the short-lived ledger is unchanged");
            assert_eq!(
                e.crowd, expected,
                "frame={frame} rows={rows} others={others}"
            );
            assert_eq!(see(&patrol(frame + 16, 0)).doubts["foe"].crowd, expected);
        }
    }

    #[test]
    fn leaving_the_rival_roster_releases_the_count_and_contacts() {
        for reason in ["own", "defeated", "ally", "ally-unit"] {
            let mut see = observer(Policy::default());
            see(&patrol(16, 20));
            let mut v = patrol(32, 0);
            match reason {
                "ally" => v["allies"] = json!(["foe"]),
                "ally-unit" => v["allies"] = json!([{"owner":"foe","id":"l1"}]),
                _ => v["players"][0][reason] = json!(true),
            }
            let k = see(&v);
            assert!(
                k.contacts.is_empty() && k.enemies.is_empty() && k.doubts.is_empty(),
                "{reason}"
            );
            let back = see(&patrol(48, 0));
            assert!(back.enemies.is_empty(), "{reason}");
            assert_eq!(back.doubts["foe"].crowd, 0, "{reason}");
        }
    }

    /// Lets the memory watch `foot` soldiers far from home for a while.
    fn verdict(foot: usize, options: &[&str]) -> Strategy {
        let policy = crate::options::Options::parse(options.iter().map(Into::into))
            .unwrap()
            .policy;
        let mut see = observer(policy);
        let mut last = Strategy::Unknown;
        for frame in (2560..4400).step_by(64) {
            last = see(&soldiers(frame, foot)).enemies["foe"].strategy;
        }
        last
    }

    #[test]
    fn only_a_counted_crowd_is_called_a_rush() {
        assert_eq!(verdict(3, &[]), Strategy::Unknown);
        assert_eq!(verdict(40, &[]), Strategy::Rush);
        // The old signal takes a patrol of seven for a rush.
        assert_eq!(verdict(7, &["--ablate", "style-belief"]), Strategy::Rush);
    }
}
