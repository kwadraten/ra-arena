//! A strategic directive survives a tactical target switch. Country IDs are
//! roster information. All build requests remain conditional on current offers.
pub(crate) mod guard;
pub(crate) mod island;
use crate::{
    combat::combatant,
    economy::*,
    geography::Geography,
    memory::Strategy,
    options::{Policy, Style},
    params::P,
    rules::Book,
    strategic::{Intel, threat},
    world::*,
};
use buro_strategy::outlook::Goal;
use serde_json::{Value, json};
use std::collections::VecDeque;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Opening {
    #[default]
    Factory,
    Oil,
    Infiltration,
    Airfield,
    Strongpoint,
    Industry,
    Island,
    ForwardIndustry,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Establish,
    Secure,
    Contain,
    Advance,
    Recover,
    Regroup,
    Rebuild,
    Finish,
}
impl Phase {
    pub(crate) fn holding(self) -> bool {
        matches!(
            self,
            Self::Contain | Self::Recover | Self::Rebuild | Self::Regroup
        )
    }

    pub(crate) fn permits_pressure(self, maneuver: Option<Goal>) -> bool {
        !self.holding() && matches!(maneuver, None | Some(Goal::Attack | Goal::Contain))
    }

    /// A development project is independent of the maneuver it accompanies.
    /// Only the latter can authorize the field army to leave.
    pub(crate) fn permits_assault(self, maneuver: Option<Goal>) -> bool {
        !self.holding()
            && maneuver.map_or(matches!(self, Self::Advance | Self::Finish), |g| {
                g == Goal::Attack
            })
    }
}

pub use crate::knowledge::Country;

fn raid_share(policy: Policy, core: usize) -> usize {
    let share = policy.knobs.get(if policy.style == Style::Control {
        P::CampaignRaidShareControlPct
    } else {
        P::CampaignRaidSharePct
    }) as usize;
    core.saturating_mul(share)
}

#[derive(Default, Clone, Debug)]
pub struct Directive {
    pub operation: crate::operations::Directive,
    pub development: crate::grand::development::Decision,
    pub trade: crate::grand::trade::Proposal,
    pub position: std::rc::Rc<crate::territory::Picture>,
    pub(crate) volley: Option<crate::swarm::Volley>,
    /// The independent opening and its fallback share a single attempt.
    pub(crate) wave_closed: bool,
    pub opening: Opening,
    pub phase: Phase,
    pub country: Country,
    pub objective: Option<Cell>,
    pub scout: Option<Cell>,
    pub reason: &'static str,
    pub age: u32,
    pub core: usize,
    pub push: usize,
    pub local_pressure: i64,
    pub field: i64,
    pub change: bool,
    pub losses: i64,
    pub raids: usize,
    pub counter: Strategy,
    pub home: Option<Cell>,
}
impl Directive {
    pub fn diagnostic(&self) -> Value {
        let pos = |x: Option<Cell>| x.map(|p| [p.0, p.1]);
        json!({"phase":format!("{:?}",self.phase),"opening":format!("{:?}",self.opening),"country":format!("{:?}",self.country),
 "age":self.age,"changed":self.change,"why":self.reason,"objective":pos(self.objective),"scout":pos(self.scout),
 "core":self.core,"threshold":self.push,"reserveLoss":self.losses,"field":self.field,"local":self.local_pressure,
 "raids":self.raids,"counter":format!("{:?}",self.counter)})
    }
    pub fn attack(&self) -> bool {
        self.trade.active()
            || (self.phase.permits_assault(self.development.goal) && !self.operation.halted())
    }

    /// Only independent, optional raids consume the raid budget. The
    /// opening infantry wave has its own roster, subject to the same veto.
    pub(crate) fn permits_detachments(&self) -> bool {
        !self.trade.active()
            && !self.operation.halted()
            && !self.phase.holding()
            && self.development.goal.is_none_or(|g| g == Goal::Attack)
    }
    pub(crate) fn raid_limit(&self) -> usize {
        if self.permits_detachments() {
            self.raids
        } else {
            0
        }
    }
    /// Only a confirmed worker can justify rounding up a small detachment.
    /// The Contain maneuver allows pressure. A home Contain phase forbids it.
    pub(crate) fn miner_limit(&self, policy: Policy) -> usize {
        let op = &self.operation;
        if !policy.knobs.on("campaign-pressure")
            || self.core < 3
            || !self.phase.permits_pressure(self.development.goal)
            || self.phase == Phase::Finish
            || self.local_pressure > 0
            || self.trade.active()
            || op.halted()
            || op.has_column()
            || op.advancing
            || op.engaged
            || op.riposte
            || op.pressure.is_some()
        {
            return 0;
        }
        if self.core == 3 || self.development.goal == Some(Goal::Contain) {
            usize::from(raid_share(policy, self.core) >= 50)
        } else {
            self.raid_limit()
        }
    }
    pub fn early_entry(&self, frame: u32) -> bool {
        self.opening == Opening::Infiltration && frame < 3000
    }
}
/// Mobile slave crews work independently of the production lane. Keep
/// this decision in the campaign even while the barracks trains its wave.
pub(crate) fn mobile_mines(t: &crate::combat::Turn<'_, '_>) -> bool {
    t.policy.mode == crate::options::MatchMode::Standard
        && !t.policy.maritime()
        && !t.map.atlas.oil_only
        && t.intel.directive.country == Country::Yuri
        && t.policy.knobs.on("yuri-economy")
}

pub(crate) fn rushing(t: &crate::combat::Turn<'_, '_>) -> bool {
    let horizon = t.policy.knobs.get(P::BeliefRushFrame).max(0) as u32;
    // The graded style belief replaces the yes-or-no signal, which takes six
    // soldiers for a rush. It reaches this point through the counter.
    t.intel.directive.counter == Strategy::Rush
        || (!t.policy.knobs.on("style-belief")
            && t.w.frame <= horizon
            && t.intel.knowledge.primary().is_some_and(|p| {
                p.belief.dominant_posture == buro_strategy::belief::Posture::EarlyRush
                    && p.belief.inferred_aggression_bps >= 6_000
            }))
}
#[derive(Default)]
pub struct Director {
    initial: Option<Cell>,
    chosen: Option<Opening>,
    phase: Phase,
    changed: u32,
    why: &'static str,
    recent: VecDeque<(u32, i64)>,
    scout: Option<(Cell, u32)>,
    pub island: Option<bool>,
    wave_closed: bool,
    observed_line: Option<FiringLine>,
    firing: Option<FiringLine>,
}

/// A free march may end while rifles are already firing. Keep the
/// coordinates and time of that opportunity, never a target alias.
struct FiringLine {
    center: Cell,
    admitted: u32,
    last: u32,
    sentry: Option<crate::swarm::Sentry>,
}
/// Public roster and room conditions for evaluating a land opening. No
/// commitments are inferred from a country name or an unconfirmed seat.
pub(crate) fn land_duel(w: &World, p: Policy) -> bool {
    land_rival(w, p).is_some_and(Country::soviet)
}

pub(crate) fn land_rival(w: &World, p: Policy) -> Option<Country> {
    let players = list(w.view, "players");
    if players.len() == 2
        && list(w.view, "allies").is_empty()
        && p.short_game == Some(true)
        && !p.maritime()
        && p.entry == crate::options::Entry::Adaptive
        && p.knobs.on("fronts")
        && p.knobs.on("campaign-search")
    {
        players
            .iter()
            .find_map(Country::rival)
            .filter(|c| *c != Country::Unknown)
    } else {
        None
    }
}

/// A survey can open the same short march against any roster. Spend
/// extra on simultaneous production only while a scout still sees the
/// unguarded capital. Rebuilding a cancelled column is never implied.
pub(crate) fn first_volley(
    w: &World,
    g: &Geography,
    p: Policy,
    country: Country,
    i: &Intel,
    b: &Book,
) -> Option<crate::swarm::Volley> {
    let mut bid = crate::swarm::Volley::offer(w, g, p, country)?;
    let at = g.atlas.opposite?;
    let light = i.knowledge.rival(w).is_some_and(|(_, e)| {
        e.capital.is_some_and(|q| q.d(at) <= 16 * 16)
            && crate::economy::exposed(e)
            && !e.behavior.pressure
            && !e.behavior.armor
            && !e.behavior.infantry
    });
    if !light && !land_duel(w, p) {
        return None;
    }
    if light
        && country.allied()
        && w.frame < 2200
        && bid.wave.train > 0
        && w.cash.is_some_and(|cash| cash >= 5_000)
        && g.visible(at)
    {
        bid.reinforce(b);
    }
    Some(bid)
}

/// Resolve the public map's ore and yard pad before the economic opening.
pub(crate) fn field_route(
    w: &World,
    g: &Geography,
    policy: Policy,
    book: &crate::playbook::Playbook,
) -> Option<(Cell, Cell)> {
    let normal = book.heart(w.home)?;
    // A lone MCV normally meets its relief column halfway. If it is
    // founding the first factory, the army will be trained at the field
    // itself. It need not retrace the route of the later reinforcements.
    if book.brief
        && book.halfway
        && !book.escorted
        && let Some(middle) = book.middle(w.home)
        && middle != normal
        && valid_pad(w, middle)
        && policy.knobs.on("camp-range")
        && industrial_start(w, g, policy, Country::read(w))
    {
        return Some(middle);
    }
    Some(normal)
}

fn valid_pad(w: &World, (ore, pad): (Cell, Cell)) -> bool {
    (18 * 18..=64 * 64).contains(&w.home.d(pad)) && pad.d(ore) <= 16 * 16
}

fn industrial_start(w: &World, g: &Geography, policy: Policy, nation: Country) -> bool {
    policy.style == Style::Balanced
        && policy.knobs.on("forward-industry")
        && policy.knobs.on("opening-mcv")
        && policy.knobs.on("field-race")
        && policy.knobs.on("expansion")
        && policy.knobs.on("map-book")
        && policy.redeploy == Some(true)
        && nation != Country::Unknown
        && (nation != Country::Yuri || policy.knobs.on("yuri-economy"))
        && if policy.knobs.on("camp-safety") {
            land_rival(w, policy).is_some()
        } else {
            land_duel(w, policy)
        }
        && w.frame < 96
        && w.bases.is_empty()
        && w.units.len() == 1
        && w.count(crate::knowledge::MCV_CODES) == 1
        && w.cash.is_some_and(|cash| cash >= 9_000)
        && !g.has_terrain()
        && !g.atlas.oil_only
        && g.atlas.camp.is_none()
}

fn opening(w: &World, g: &Geography, policy: Policy, nation: Country) -> Opening {
    if industrial_start(w, g, policy, nation)
        && g.atlas.heart.is_some_and(|field| valid_pad(w, field))
    {
        return Opening::ForwardIndustry;
    }
    local_opening(w, g, policy, nation)
}

fn local_opening(w: &World, g: &Geography, policy: Policy, nation: Country) -> Opening {
    let threshold = |p: P| policy.knobs.get(p);
    let distance = g.atlas.opposite.map(|p| p.d(w.home));
    let oil_radius = threshold(P::CampaignOpeningOilRadius);
    let oil = g
        .atlas
        .sites
        .iter()
        .filter(|(k, p)| *k == crate::knowledge::OIL_DEFAULT && p.d(w.home) <= oil_radius)
        .count();
    let opponent = list(w.view, "players")
        .iter()
        .find(|v| v["own"] == false)
        .map(|v| text(v, "country"))
        .unwrap_or_default();
    if policy.style == Style::Pressure
        && distance.is_some_and(|d| d <= threshold(P::CampaignOpeningPressureDistance))
    {
        return Opening::Infiltration;
    }
    if policy.style == Style::Economy {
        return if oil > 0 {
            Opening::Oil
        } else {
            Opening::Industry
        };
    }
    if policy.style == Style::Control
        || nation == Country::France
            && distance.is_some_and(|d| d < threshold(P::CampaignOpeningFranceStrongpointDistance))
    {
        return Opening::Strongpoint;
    }
    if nation == Country::Korea
        && distance.is_none_or(|d| d >= threshold(P::CampaignOpeningKoreaAirfieldDistance))
    {
        return Opening::Airfield;
    }
    if distance.is_some_and(|d| d < threshold(P::CampaignOpeningCloseInfiltrationDistance))
        && Country::from_house(opponent) != Country::Yuri
        && nation != Country::Britain
    {
        return Opening::Infiltration;
    }
    if oil >= 1 {
        return Opening::Oil;
    }
    if distance.is_some_and(|d| d >= threshold(P::CampaignOpeningFarIndustryDistance)) {
        return Opening::Industry;
    }
    Opening::Factory
}
fn choose_scout(w: &World, g: &Geography, i: &Intel, home: Cell, kind: Opening) -> Option<Cell> {
    let mut sites = Vec::new();
    if let Some(p) = g.atlas.opposite {
        sites.push((
            p,
            if kind == Opening::Infiltration {
                6500
            } else {
                3600
            },
        ));
    }
    for &(ref code, p) in &g.atlas.sites {
        if w.bases.iter().any(|b| b.pos == p) {
            continue;
        }
        sites.push((p, crate::knowledge::scout_site_priority(code)));
    }
    for f in &g.atlas.fields {
        sites.push((f.pos, 600 + f.gems.min(40) * 26 + f.cells.min(80) * 5));
    }
    for contact in &i.knowledge.contacts {
        if contact.fixed && contact.quality < 100 {
            sites.push((contact.cell, contact.value.min(4300) + 1300));
        }
    }
    sites
        .into_iter()
        .filter(|(p, _)| {
            g.unscouted(*p, w.frame, 513) && !i.knowledge.hazards.iter().any(|h| h.contains(*p))
        })
        .max_by_key(|(p, v)| {
            let age = g.age(*p, w.frame).unwrap_or(4000).min(4000) as i32;
            *v + age / 2 - home.d(*p).isqrt() * 17
        })
        .map(|x| x.0)
}
impl Director {
    /// A lost column remains lost even when reserves arrive at the same instant.
    /// Keep the normal phase hysteresis and never displace a home emergency.
    pub(crate) fn commit(
        &mut self,
        now: u32,
        d: &mut Directive,
        operation: crate::operations::Directive,
        development: crate::grand::development::Decision,
    ) {
        if operation.repulsed()
            && !d.phase.holding()
            && d.phase != Phase::Finish
            && !d.trade.active()
        {
            self.phase = Phase::Regroup;
            self.changed = now;
            self.why = "column repulsed";
            d.phase = self.phase;
            d.change = true;
            d.reason = self.why;
            d.age = 0;
        }
        d.operation = operation;
        d.development = development;
        self.commit_wave(now, d);
        d.raids = d.raid_limit();
    }

    fn commit_wave(&mut self, now: u32, d: &mut Directive) {
        let previous = self.firing.take();
        let contact = self.observed_line.take().filter(|l| l.last == now);
        if d.permits_detachments() {
            self.firing = d.volley.and(contact);
            return;
        }

        // Securing the economy need not interrupt a paid-for volley. Only
        // a continuous contact may finish, with no recruits or new march.
        let Some(mut v) = d.volley.take() else { return };
        let (Some(line), Some(mut current)) = (previous, contact) else {
            return;
        };
        let elapsed = now.saturating_sub(line.admitted);
        if d.development.goal != Some(Goal::Secure)
            || d.development.pressure > 0
            || d.phase.holding()
            || d.trade.active()
            || d.operation.halted()
            || current.center != line.center
            || current.sentry.is_some() != line.sentry.is_some()
            || current
                .sentry
                .as_ref()
                .is_some_and(|s| !s.finishing(elapsed))
            || !(1..=48).contains(&now.saturating_sub(line.last))
            || elapsed > 384
        {
            return;
        }
        current.admitted = line.admitted;
        v.hold = Some(current.center);
        self.firing = Some(current);
        d.volley = Some(v);
    }

    pub fn decide(
        &mut self,
        w: &World,
        g: &Geography,
        b: &Book,
        i: &Intel,
        policy: Policy,
    ) -> Directive {
        if self.recent.back().is_some_and(|&(at, _)| w.frame < at) {
            *self = Self::default();
        }
        let home = *self.initial.get_or_insert(w.home);
        let country = Country::read(w);
        let choice = *self.chosen.get_or_insert_with(|| {
            let proposed = opening(w, g, policy, country);
            if proposed == Opening::ForwardIndustry
                && policy.knobs.on("camp-safety")
                && !guard::ready(w, g, b, policy, country)
            {
                local_opening(w, g, policy, country)
            } else {
                proposed
            }
        });
        let kind = if self.island == Some(true) {
            Opening::Island
        } else {
            choice
        };
        let volley = match kind {
            Opening::Island | Opening::ForwardIndustry => None,
            _ if self.wave_closed => None,
            _ => first_volley(w, g, policy, country, i, b),
        };
        let own = w
            .units
            .iter()
            .filter(|u| combatant(b, u.code))
            .filter(|u| {
                i.knowledge.links.reversible_cells.is_empty()
                    || !i
                        .knowledge
                        .links
                        .reversible_cells
                        .contains(&(u.pos, u.code.to_owned()))
            })
            .map(|&u| (u, b.profile(u)))
            .collect::<Vec<_>>();
        // Release the bid before operations reserve any soldiers. A
        // previously authorized firing line still has its normal finish.
        if self.firing.is_none() && volley.is_some_and(|v| v.screened(w, g, i, &own)) {
            self.wave_closed = true;
        }
        let volley = volley.filter(|_| !self.wave_closed);
        let core = own
            .iter()
            .filter(|(u, s)| {
                !s.air
                    && s.speed > 0
                    && (crate::valuation::line(*s, u.category)
                        || s.control_slots > 0
                        || s.primary.spawner)
            })
            .count();
        let field = own
            .iter()
            .filter(|(_, s)| {
                threat(*s) > 0
                    || s.primary.effect == crate::rules::Effect::Control && s.control_slots > 0
            })
            .map(|(u, s)| i64::from(crate::valuation::strength(*s, u.hp.unwrap_or(100))))
            .sum::<i64>();
        self.recent.push_back((w.frame, field));
        while self.recent.len() > 48
            || self
                .recent
                .front()
                .is_some_and(|(at, _)| w.frame.saturating_sub(*at) > 640)
        {
            self.recent.pop_front();
        }
        let losses = self
            .recent
            .iter()
            .map(|p| p.1)
            .max()
            .unwrap_or(field)
            .saturating_sub(field);
        let opponent = i.knowledge.primary();
        let counter = opponent.map_or(Strategy::Unknown, |p| p.strategy);
        let local_pressure = i
            .knowledge
            .enemies
            .values()
            .map(|p| p.pressure)
            .sum::<i64>();
        let base = match policy.style {
            Style::Balanced => 4,
            Style::Pressure => 3,
            Style::Control => 5,
            Style::Economy => 6,
        };
        let adjustment = match counter {
            Strategy::Expansion | Strategy::Superweapon => -1,
            Strategy::MassArmor => 1,
            _ => 0,
        };
        let push =
            (base + adjustment + policy.knobs.get(P::CampaignPushOffset)).clamp(2, 12) as usize;
        let yard = w.count(YARD) > 0;
        let attacked = w.bases.iter().any(|o| {
            (YARD.contains(&o.code) || REFINERY.contains(&o.code) || FACTORY.contains(&o.code))
                && o.hp.is_some_and(|hp| hp < 65)
        });
        let objective = i.objective.or(i.knowledge.stale_goal).or(g.atlas.opposite);
        let paid = volley.is_some_and(|v| v.wave.train == 0)
            && yard
            && policy.knobs.on("volley-anchor")
            && (country.allied() || policy.knobs.on("volley-sentry"));
        let previous = self
            .firing
            .as_ref()
            .filter(|l| paid && (1..=48).contains(&w.frame.saturating_sub(l.last)));
        let contact = if losses < field
            && !attacked
            && local_pressure == 0
            && policy.knobs.on("volley-contact")
        {
            // Only the existing GI line may bias the loss decision.
            let prior = previous.filter(|_| country.allied()).map(|l| l.center);
            volley.and_then(|v| v.contact_at(w, i, &own, objective, prior))
        } else {
            None
        };
        self.observed_line = contact.filter(|_| paid).and_then(|center| {
            let sentry = if country.allied() {
                None
            } else {
                let old = previous
                    .filter(|p| p.center == center)
                    .and_then(|p| p.sentry.as_ref());
                Some(crate::swarm::Sentry::observe(center, b, i, &own, old)?)
            };
            Some(FiringLine {
                center,
                admitted: w.frame,
                last: w.frame,
                sentry,
            })
        });
        let holding_contact =
            contact.is_some() && volley.is_some_and(crate::swarm::Volley::holds_after_losses);
        let rebuilding = !yard
            && (w.count(crate::knowledge::MCV_CODES) > 0
                || w.count(FACTORY) > 0 && w.count(crate::knowledge::REPAIR_CODES) > 0);
        let funded = w.count(&[crate::knowledge::OIL_DEFAULT]) > 0
            || w.count(REFINERY) > 0
                && (w.count(MINER) > 0
                    || w.count(&[crate::knowledge::yard_links_for(
                        crate::knowledge::Faction::Yuri,
                    )
                    .refinery])
                        > 0)
            || w.cash.is_some_and(|v| v >= 650);
        let reinforcing = funded
            && (w.count(FACTORY) > 0
                || w.count(BARRACKS) > 0
                || list(w.view, "production").iter().any(|q| {
                    matches!(
                        text(q, "category"),
                        "vehicle" | "infantry" | "aircraft" | "naval"
                    )
                }));
        let (desired, reason, urgent) = if rebuilding && w.frame > 128 {
            (Phase::Rebuild, "restore construction", true)
        } else if !yard && w.frame > 128 && reinforcing {
            if local_pressure > 0 || attacked {
                (Phase::Contain, "protect last production", true)
            } else if losses > field / 2 || core < push {
                (Phase::Regroup, "rebuild field army", true)
            } else {
                (Phase::Advance, "replacement line alive", false)
            }
        } else if !yard && w.frame > 128 && (core > 0 || field >= 400) {
            (Phase::Finish, "limited replacements", true)
        } else if local_pressure >= (field / 3).max(550)
            || attacked && local_pressure >= i64::from(policy.knobs.get(P::CampaignContainPressure))
        {
            (Phase::Contain, "threat near home", true)
        } else if losses >= 1500 && losses > field / 2 && yard && !holding_contact {
            (Phase::Regroup, "recent force loss", true)
        } else if w.frame > 3200
            && yard
            && (w.count(REFINERY) == 0
                || w.count(FACTORY) == 0 && core == 0 && w.frame > 5400 && volley.is_none())
        {
            (Phase::Recover, "missing infrastructure", true)
        } else if w.count(FACTORY) == 0 && w.frame < 4700 {
            (Phase::Establish, "opening prerequisites", false)
        } else if core >= push
            || !yard
            || counter == Strategy::Superweapon && core >= 2
            || field > 8000
            || w.frame > 16000 && core >= 2
        {
            (Phase::Advance, "strike window", false)
        } else {
            (Phase::Secure, "build local advantage", false)
        };
        let age = w.frame.saturating_sub(self.changed);
        let change = self.why.is_empty() || self.phase != desired && (urgent || age >= 224);
        if change {
            self.changed = w.frame;
            self.why = reason;
            self.phase = desired;
        }
        if !policy.knobs.on("scouting") {
            self.scout = None;
        } else if self.scout.is_none_or(|(p, at)| {
            g.visible(p) || w.frame.saturating_sub(at) >= 512 || w.frame % 256 < 16
        }) {
            self.scout = choose_scout(w, g, i, home, kind).map(|p| (p, w.frame));
        }
        let raids = if self.phase.holding() || core < 4 {
            0
        } else {
            (raid_share(policy, core) / 100)
                .min(5)
                .min(core.saturating_sub(3))
        };
        Directive {
            position: Default::default(),
            operation: Default::default(),
            trade: Default::default(),
            development: Default::default(),
            country,
            phase: self.phase,
            reason: self.why,
            change,
            core,
            push,
            field,
            losses,
            local_pressure,
            counter,
            objective,
            raids,
            volley: volley.filter(|_| !self.phase.holding()),
            wave_closed: self.wave_closed,
            opening: kind,
            home: Some(home),
            scout: self.scout.map(|v| v.0),
            age: w.frame.saturating_sub(self.changed),
        }
    }
}
#[cfg(test)]
mod tests;
