//! Compare returning, racing remaining bases, and exchanging production.
//! Rebind every attacker each cycle. Never target a remembered object by ID.
use crate::{
    combat::{Turn, combatant},
    rules::{Book, Kind, Stats},
    strategic::{REBUILD, point, price},
    world::*,
};
use ares_search::SCALE;
use ares_strategy::race::{self, Balance, Choice, Salvo, Siege, Site};
use ares_tasks::Actor;
#[cfg(test)]
mod tests;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone, Debug)]
pub struct Proposal {
    pub choice: Choice,
    pub owner: String,
    pub goal: Option<Cell>,
    pub force: BTreeSet<Actor>,
    pub balance: Balance,
    pub trials: usize,
    pub nodes: usize,
    pub since: u32,
    pub held: bool,
    pub liquidate: bool,
}
impl Proposal {
    pub fn active(&self) -> bool {
        self.choice != Choice::Defend && self.goal.is_some()
    }
    pub fn diagnostic(&self) -> Value {
        let b = self.balance;
        let trial = |q: race::Estimate| {
            json!({"first":q.first_at,"clear":q.clear,"sites":q.removed,
            "value":q.value,"attrition":q.casualties})
        };
        json!({"choice":format!("{:?}",self.choice),"target":self.owner,
            "objective":self.goal.map(|c|[c.0,c.1]),"eligible":self.force.len(),"attacking":trial(b.attack),
            "threat":trial(b.threat),"relief":b.relief,"opponents":b.rivals,"thirdParty":b.third_party,
            "uncertainty":b.uncertainty,"fallback":b.fallback,"rebuild":b.rebuilding,"short":b.short_game,
            "field":b.surviving_field,"trials":self.trials,"nodes":self.nodes,
            "since":self.since,"held":self.held,"liquidate":self.liquidate})
    }
}

#[derive(Default)]
pub struct Memory {
    active: Option<Proposal>,
    since: u32,
    losing: Option<u32>,
    last: Option<u32>,
    pub flips: u32,
    pub entries: u32,
    pub exits: u32,
    pub held: u32,
}
impl Memory {
    fn changed(&self, a: &Proposal, b: &Proposal) -> bool {
        a.choice != b.choice || a.owner != b.owner || a.goal != b.goal
    }
    fn goal_alive(t: &Turn, p: &Proposal) -> bool {
        p.goal.is_none_or(|g| {
            t.intel
                .targets
                .iter()
                .any(|e| e.enemy && text(e.object.raw, "owner") == p.owner && e.center() == g)
        })
    }
    fn preserved(t: &Turn, p: &Proposal, since: u32, held: bool) -> Proposal {
        let mut p = p.clone();
        p.force.retain(|id| t.ids.get(*id).is_some());
        p.since = since;
        p.held = held;
        p
    }
    pub fn update(&mut self, t: &Turn, raw: Proposal) -> Proposal {
        let now = t.w.frame;
        let knobs = &t.policy.knobs;
        if self.last.is_some_and(|f| now <= f || now - f > 192) {
            self.active = None;
            self.losing = None;
        }
        self.last = Some(now);
        let hold = knobs.get(crate::params::P::TradeMinHoldFrames).max(0) as u32;
        let confirm = knobs.get(crate::params::P::TradeExitConfirmFrames).max(0) as u32;
        let previous = self.active.clone();
        let keep_held = |this: &mut Self, p: &Proposal| -> Option<Proposal> {
            let mut held = Self::preserved(t, p, this.since, true);
            if held.force.is_empty() {
                return None;
            }
            this.held = this.held.saturating_add(1);
            held.held = true;
            Some(held)
        };
        if raw.active() {
            self.losing = None;
            if let Some(prev) = previous.as_ref() {
                if !self.changed(prev, &raw) {
                    let mut p = raw;
                    p.since = prev.since;
                    p.held = false;
                    self.since = p.since;
                    self.active = Some(p.clone());
                    return p;
                }
                if now.saturating_sub(self.since) < hold
                    && Self::goal_alive(t, prev)
                    && let Some(p) = keep_held(self, prev)
                {
                    self.active = Some(p.clone());
                    return p;
                }
                self.since = now;
                self.flips = self.flips.saturating_add(1);
                self.entries = self.entries.saturating_add(1);
                let mut p = raw;
                p.since = now;
                p.held = false;
                self.active = Some(p.clone());
                return p;
            }
            self.since = now;
            self.flips = self.flips.saturating_add(1);
            self.entries = self.entries.saturating_add(1);
            let mut p = raw;
            p.since = now;
            p.held = false;
            self.active = Some(p.clone());
            return p;
        }
        let Some(prev) = previous.as_ref() else {
            return raw;
        };
        if !Self::goal_alive(t, prev) {
            self.active = None;
            self.losing = None;
            self.flips = self.flips.saturating_add(1);
            self.exits = self.exits.saturating_add(1);
            return raw;
        }
        if now.saturating_sub(self.since) < hold
            && let Some(p) = keep_held(self, prev)
        {
            self.active = Some(p.clone());
            return p;
        }
        let losing = *self.losing.get_or_insert(now);
        if now.saturating_sub(losing) < confirm
            && let Some(p) = keep_held(self, prev)
        {
            self.active = Some(p.clone());
            return p;
        }
        self.active = None;
        self.losing = None;
        self.flips = self.flips.saturating_add(1);
        self.exits = self.exits.saturating_add(1);
        raw
    }
    pub fn diagnostic(&self) -> Value {
        json!({
            "active": self.active.is_some(),
            "since": self.since,
            "flips": self.flips,
            "entries": self.entries,
            "exits": self.exits,
            "held": self.held,
        })
    }
}

#[derive(Clone, Copy)]
struct Piece<'a> {
    unit: Object<'a>,
    stats: Stats,
    denial: i32,
    base: bool,
    orders: Option<Actor>,
}
impl Piece<'_> {
    fn combat(self, book: &Book) -> bool {
        let s = self.stats;
        !self.base
            && combatant(book, self.unit.code)
            && s.body_known
            && s.speed > 0
            && !s.air
            && !s.naval
            && !s.building
            && !s.engineer
            && !s.spy
            && s.control_slots == 0
            && self.unit.hp.unwrap_or(100) >= 25
    }
    fn value(self) -> i32 {
        crate::valuation::strength(self.stats, self.unit.hp.unwrap_or(100).clamp(1, 100))
    }
    fn dist(self, o: Piece) -> i32 {
        let (a, b) = o.stats.footprint;
        let extra = if o.stats.building {
            (a.max(b) - 1).clamp(0, 6) * SCALE / 2
        } else {
            0
        };
        (point(self.unit.pos).distance(point(o.unit.pos)) - extra).max(0)
    }
    fn salvo(self, o: Piece) -> Option<Salvo> {
        let hit = self.stats.hit(&o.stats);
        if hit.damage <= 0
            || hit.reload <= 0
            || hit.suicide
            || self.stats.speed <= 0
            || self.stats.ammo == 0
        {
            return None;
        }
        let d = self.dist(o);
        let mut travel = (d - hit.range).max(hit.min - d).max(0);
        if o.base && travel > 0 && o.stats.speed >= self.stats.speed {
            return None;
        }
        travel = travel.saturating_mul(5) / 4;
        let mut arrive = travel / self.stats.speed.max(1);
        let slot = self.stats.selected(&o.stats)?;
        arrive += slot.flight(d.min(hit.range)).unwrap_or(0).clamp(0, 128);
        let burst = i32::from(hit.burst.max(1));
        Some(Salvo {
            arrive: arrive.clamp(0, 60000) as u32,
            damage: hit.damage.saturating_mul(burst).min(1_000_000) as u32,
            reload: (hit.reload + 4 * (burst - 1)) as u32,
        })
    }
    fn threatens(self, other: Piece) -> u32 {
        let h = self.stats.hit(&other.stats);
        if h.damage <= 0 || h.reload <= 0 || h.suicide {
            return 0;
        }
        let burst = i32::from(h.burst.max(1));
        (h.damage.min(10000) * burst * 128 / (h.reload + (burst - 1) * 4)).min(20000) as u32
    }
    fn site(self) -> bool {
        self.stats.counts_as_building() || self.base
    }
    fn productive(self, book: &Book) -> bool {
        matches!(
            book.kind(self.unit.code),
            Kind::ConYard | Kind::Factory | Kind::Refinery | Kind::Superweapon
        ) || self.base
    }
}
fn at_site(u: Piece, sites: &[Piece], radius: i32) -> bool {
    sites
        .iter()
        .any(|o| u.unit.pos.d(o.unit.pos) <= radius * radius)
}
pub fn liquidate(t: &Turn) -> Option<Proposal> {
    let flags = t.policy.knobs;
    if !flags.on("base-trade") || !flags.on("fronts") || t.policy.short_game.is_none() {
        return None;
    }
    let rush = t.intel.directive.counter == crate::memory::Strategy::Rush
        || t.intel.knowledge.primary().is_some_and(|p| {
            p.belief.dominant_posture == ares_strategy::belief::Posture::EarlyRush
                && p.belief.inferred_aggression_bps >= 6_000
        });
    if !rush || t.intel.knowledge.enemies.len() > 1 {
        return None;
    }
    let radius = flags.get(crate::params::P::TradeEmptyRadius).max(1);
    let radius = radius.saturating_mul(radius);
    let max_age = flags.get(crate::params::P::TradeEmptyAge).max(60) as u32;
    let mut home = None;
    for (owner, est) in &t.intel.knowledge.enemies {
        let Some(capital) = est.capital.or_else(|| {
            t.intel
                .knowledge
                .contacts
                .iter()
                .filter(|c| c.owner == *owner && c.fixed && t.book.kind(&c.code) == Kind::ConYard)
                .min_by_key(|c| c.cell)
                .map(|c| c.cell)
        }) else {
            continue;
        };
        let recent_base = t.intel.knowledge.contacts.iter().any(|c| {
            c.owner == *owner
                && c.fixed
                && c.cell.d(capital) <= radius
                && t.w.frame.saturating_sub(c.seen) <= max_age
        });
        let defenders = t.intel.knowledge.contacts.iter().any(|c| {
            c.owner == *owner
                && !c.fixed
                && c.cell.d(capital) <= radius
                && t.w.frame.saturating_sub(c.seen) <= max_age
        });
        if recent_base && !defenders {
            home = Some((owner.clone(), capital));
            break;
        }
    }
    let (owner, goal) = home?;
    let mut force = BTreeSet::new();
    for &u in &t.w.units {
        let s = t.book.profile(u);
        if !combatant(t.book, u.code)
            || s.building
            || s.speed <= 0
            || s.air
            || s.naval
            || s.spy
            || s.engineer
            || s.control_slots > 0
            || !u.can("march")
        {
            continue;
        }
        force.insert(t.ids.id(u));
    }
    if force.is_empty() {
        return None;
    }
    Some(Proposal {
        choice: Choice::Exchange,
        owner,
        goal: Some(goal),
        force,
        balance: Balance {
            short_game: t.policy.short_game,
            ..Default::default()
        },
        trials: 1,
        liquidate: true,
        ..Default::default()
    })
}

fn raiders<'a>(
    book: &Book,
    army: &[Piece<'a>],
    sites: &[Piece],
    ours: bool,
    window: u32,
) -> Vec<Piece<'a>> {
    let mut v = army
        .iter()
        .copied()
        .filter(|u| {
            u.combat(book)
                && (!ours || u.orders.is_some())
                && sites
                    .iter()
                    .any(|&d| u.salvo(d).is_some_and(|x| x.arrive <= window))
        })
        .collect::<Vec<_>>();
    v.sort_by_key(|u| (std::cmp::Reverse(u.value()), u.unit.pos, u.unit.code));
    v.truncate(24);
    v
}
fn siege(
    book: &Book,
    sites: &[Piece],
    assault: &[Piece],
    defense: &[Piece],
    incomplete: bool,
) -> Siege {
    let mut s = Siege {
        incomplete,
        ..Default::default()
    };
    let Some(&lead) = assault.first() else {
        return s;
    };
    let slow = assault
        .iter()
        .map(|u| u.stats.speed)
        .min()
        .unwrap_or(1)
        .max(1);
    s.hit_points = assault
        .iter()
        .map(|a| a.stats.hp(a.unit).clamp(0, 1000000) as u32)
        .sum();
    for &defender in defense {
        if !defender.site() && at_site(defender, sites, 12) && !defender.base {
            s.guards = (s.guards + defender.threatens(lead)).min(100000);
        }
    }
    for &target in sites {
        let o = target.unit;
        let hp = target.stats.hp(o).max(1) as u32;
        let reserve_hp = if target.stats.click_repair {
            (target.stats.full.max(1) as u32)
                .saturating_sub(hp)
                .min(hp / 4)
        } else {
            0
        };
        let value = price(target.stats).clamp(1, 100000);
        let denial = target
            .denial
            .clamp(0, 4000)
            .max(if target.productive(book) {
                value / 3
            } else {
                0
            });
        s.sites.push(Site {
            hp,
            value,
            disruption: denial,
            reserve_hp,
            fire: assault.iter().filter_map(|u| u.salvo(target)).collect(),
            threat: target.threatens(lead),
            mobile: target.base,
            required: target.site(),
        });
        for &next in sites {
            let distance = target.dist(next);
            let from = (distance - 4 * SCALE).max(0) / slow;
            s.moves.push(from.min(60000) as u32);
        }
    }
    s
}
fn home_relief(force: &[Piece], opposing: &[Piece]) -> Option<u32> {
    let mut returns = force
        .iter()
        .filter_map(|u| {
            let eta = opposing
                .iter()
                .filter_map(|&e| u.salvo(e))
                .map(|p| p.arrive)
                .min()?;
            Some((eta, u.value()))
        })
        .collect::<Vec<_>>();
    returns.sort_unstable();
    let mut needed = (opposing.iter().map(|v| v.value()).sum::<i32>() * 2 / 3).max(400);
    for (eta, value) in returns {
        needed -= value;
        if needed <= 0 {
            return Some(eta);
        }
    }
    None
}
fn trimmed<'a>(book: &Book, all: &[Piece<'a>], opponents: &[Piece]) -> (Vec<Piece<'a>>, bool) {
    let mut sites = all
        .iter()
        .copied()
        .filter(|p| p.site() && p.stats.body_known)
        .collect::<Vec<_>>();
    let incomplete = sites.len() > race::LIMIT
        || all
            .iter()
            .any(|o| !o.stats.body_known && (o.site() || o.stats.building));
    if sites.len() > race::LIMIT {
        sites.sort_by_cached_key(|p| {
            (
                !p.productive(book),
                opponents
                    .iter()
                    .filter(|o| o.combat(book))
                    .map(|o| o.unit.pos.d(p.unit.pos))
                    .min(),
                p.unit.pos,
            )
        });
        sites.truncate(race::LIMIT);
    }
    sites.sort_by_key(|p| (p.unit.pos, p.unit.code));
    (sites, incomplete)
}

// Estimate the cost of a wrong inference separately from the demolition
// clock. A remembered outpost is enough to disallow a terminal projection.
fn unresolved(t: &Turn, owner: &str, away: &[Piece]) -> (bool, bool, u32) {
    let mut uncertain = 64u32;
    let mut missed = false;
    let mut rebuilding = false;
    let assets = t.intel.knowledge.enemies.get(owner);
    for c in t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.owner == owner && c.seen < t.w.frame)
    {
        let s = t.book.get(&c.code, &c.category, 0, None);
        if t.book.base_unit(&c.code) || s.counts_as_building() {
            missed = true;
            uncertain = uncertain.saturating_add(128);
        } else if !c.fixed && c.quality >= 60 && away.iter().any(|a| a.unit.pos.d(c.cell) <= 324) {
            uncertain = uncertain.saturating_add(32);
        }
    }
    let has = |id: &str| away.iter().any(|p| p.unit.code == id);
    if !away
        .iter()
        .any(|p| t.book.kind(p.unit.code) == Kind::ConYard || p.base)
    {
        // No sighting of an actual hub. One outer structure is poor evidence
        // of a house's last base, especially during the opening.
        uncertain = uncertain.saturating_add(160);
        missed |= t.w.frame < 4000 || !away.iter().any(|x| x.productive(t.book));
    }
    if REBUILD.iter().any(|&(_, f, dep, _)| has(f) && has(dep)) {
        rebuilding = true;
        uncertain = uncertain.saturating_add(144);
    }
    if let Some(e) = assets {
        uncertain = uncertain.saturating_add((e.plausible_reserve.max(0) / 50).min(160) as u32);
    }
    (missed, rebuilding, uncertain.min(1600))
}

pub fn search(t: &Turn) -> Proposal {
    let mut out = Proposal::default();
    let flags = t.policy.knobs;
    if !flags.on("strategy-search")
        || !flags.on("base-trade")
        || !flags.on("fronts")
        || t.policy.short_game.is_none()
        || t.book.registered.is_empty()
        || t.w.units.is_empty()
        || t.intel.targets.is_empty()
    {
        return out;
    }
    let window = flags.get(crate::params::P::TradeArrivalWindow).max(60) as u32;
    let reversible = &t.intel.knowledge.links.reversible_cells;
    let ours =
        t.w.bases
            .iter()
            .chain(&t.w.units)
            .copied()
            .filter(|o| reversible.is_empty() || !reversible.contains(&(o.pos, o.code.to_owned())))
            .map(|o| {
                let stats = t.book.profile(o);
                let orders = if !stats.building
                    && o.can("march")
                    && text(o.raw, "mode") != "repair"
                    && t.w.units.iter().any(|u| u.id == o.id)
                {
                    Some(t.ids.id(o))
                } else {
                    None
                };
                Piece {
                    unit: o,
                    stats,
                    denial: 0,
                    base: t.book.base_unit(o.code),
                    orders,
                }
            })
            .collect::<Vec<_>>();
    let mut by_house = BTreeMap::new();
    for e in t.intel.targets.iter().filter(|e| e.enemy) {
        let owner = text(e.object.raw, "owner");
        if owner.is_empty() {
            continue;
        }
        by_house.entry(owner).or_insert_with(Vec::new).push(Piece {
            unit: e.object,
            stats: e.stats,
            denial: e.disruption.denial,
            base: t.book.base_unit(e.object.code),
            orders: None,
        });
    }
    let all = by_house.values().flatten().copied().collect::<Vec<_>>();
    let (home, partial_home) = trimmed(t.book, &ours, &all);
    let invaders = raiders(t.book, &all, &home, false, window);
    if home.is_empty() || invaders.is_empty() {
        return out;
    }
    let threat = siege(t.book, &home, &invaders, &ours, partial_home).estimate(false);
    if threat.first_at.is_none() {
        return out;
    }
    let rivals = t.intel.directive.position.rivals.max(by_house.len());
    let fallback = home.iter().any(|s| {
        !at_site(*s, &invaders, 30)
            && !t
                .intel
                .knowledge
                .hazards
                .iter()
                .any(|h| h.contains(s.unit.pos))
    });
    let mut best = None;
    for (name, enemy) in by_house.into_iter().take(8) {
        let (sites, partial) = trimmed(t.book, &enemy, &ours);
        if sites.is_empty() {
            continue;
        }
        let assault = raiders(t.book, &ours, &sites, true, window)
            .into_iter()
            .filter(|u| !at_site(*u, &home, 12) && !at_site(*u, &invaders, 10))
            .collect::<Vec<_>>();
        if assault.is_empty() {
            continue;
        }
        let (incomplete, rebuilding, uncertainty) = unresolved(t, name, &enemy);
        let attack = siege(t.book, &sites, &assault, &enemy, incomplete || partial).estimate(true);
        let reserve = t
            .intel
            .knowledge
            .enemies
            .iter()
            .filter(|(owner, _)| owner.as_str() != name)
            .map(|(_, e)| e.pressure.max(e.field / 3))
            .max()
            .unwrap_or(0)
            .clamp(0, 100000) as i32;
        let third_party = reserve.max((rivals.saturating_sub(1) as i32) * 550);
        let strength = assault.iter().map(|a| a.value()).sum::<i32>();
        let hp = assault
            .iter()
            .map(|a| a.stats.hp(a.unit).max(0) as u32)
            .sum::<u32>()
            .max(1);
        let surviving_field = (i64::from(strength)
            * i64::from(hp.saturating_sub(attack.casualties))
            / i64::from(hp)) as i32;
        let balance = Balance {
            attack,
            threat,
            relief: home_relief(&assault, &invaders),
            short_game: t.policy.short_game,
            rivals,
            uncertainty,
            fallback,
            third_party,
            surviving_field,
            rebuilding,
        };
        let choice = balance.choice();
        let key = (
            choice == Choice::Race,
            choice == Choice::Exchange,
            attack.value,
            std::cmp::Reverse(attack.first_at.unwrap_or(race::NEVER)),
        );
        if best.is_none_or(|v| key > v) {
            best = Some(key);
            out.goal = attack.first.map(|j| sites[j].unit.pos);
            out.owner = name.to_string();
            out.force = assault.iter().filter_map(|u| u.orders).collect();
            out.choice = choice;
            out.balance = balance;
        }
        out.nodes += attack.nodes;
        out.trials += 1;
    }
    out.nodes += threat.nodes;
    out
}
