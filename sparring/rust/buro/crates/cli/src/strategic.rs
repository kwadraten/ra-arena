//! Marginal targets under partial observability. All power totals are for one visible owner.
//! Unobserved buildings can overturn a projected outage, so do not count it as a kill.
use crate::{
    // Child modules still consume the legacy economy tables until later
    // migration batches; this module itself uses catalog queries below.
    economy::*,
    options::{Policy, Style},
    rules::{Book, Kind, Role, Stats},
    world::*,
};
use buro_search::{Point, SCALE};
mod finish;
mod technology;
use std::collections::BTreeMap;

pub const REBUILD: &[(&str, &str, &str, &str)] = crate::knowledge::REBUILD_ROWS;
pub const SUPER: &[&str] = crate::knowledge::SUPERWEAPON_CODES;
pub fn building(o: Object) -> bool {
    matches!(o.category, "building" | "defense")
}
pub fn point(Cell(x, y): Cell) -> Point {
    Point(x * SCALE, y * SCALE)
}
pub fn output(s: Stats, u: Object) -> i32 {
    if s.power <= 0 {
        s.power
    } else {
        s.power * u.hp.unwrap_or(100) / 100
    }
}
pub fn price(s: Stats) -> i32 {
    if s.cost_known {
        s.price.max(1)
    } else if s.building {
        650
    } else {
        s.price.max(200)
    }
}
pub fn threat(s: Stats) -> i32 {
    [s.primary, s.secondary]
        .iter()
        .map(|p| {
            if p.reload <= 0 || p.effect != crate::rules::Effect::Damage {
                return 0;
            }
            (p.base.max(0) as i64 * p.burst as i64 * 100 / p.reload as i64).min(5000) as i32
        })
        .max()
        .unwrap_or(0)
}
fn owner(o: Object<'_>) -> &str {
    text(o.raw, "owner")
}

/// A rival's bunker as it meets an attack. The list of enemies does not tell
/// who is inside. An empty one has no gun in the rules and would count as a
/// harmless building, so it is read as full of the cheapest fitting soldiers.
pub fn garrisoned(book: &Book, site: Stats) -> Stats {
    crew_estimate(book, site, site.capacity)
}

/// When uniforms are hidden, apply the known number of occupants once.
pub(crate) fn crew_estimate(book: &Book, site: Stats, people: i32) -> Stats {
    if !site.building
        || !site.can_occupy
        || !site.occupy_fire
        || !(1..=site.capacity).contains(&people)
    {
        return site;
    }
    crate::knowledge::BASIC_INFANTRY_CODES
        .iter()
        .map(|c| book.get(c, "infantry", 0, None))
        .filter(|s| s.occupier && s.cost_known)
        .min_by_key(|s| s.price)
        .map_or(site, |crew| book.shelter.manned(site, crew, people))
}

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub disruption: crate::disruption::Loss,
    pub technology: i32,
    pub object: Object<'a>,
    pub stats: Stats,
    pub enemy: bool,
    pub value: i32,
    pub chain: i32,
    pub danger: i32,
    /// Counterfactual for removing this producer from the visible grid.
    pub would_cut_power: bool,
    /// Catalog role prior for the target type, in the rules-filtered form.
    pub miner: bool,
}
impl Target<'_> {
    /// Common veto for local fire, the siege planner and front targeting.
    pub(crate) fn acceptable_blast(&self) -> bool {
        self.chain >= -self.value
    }
    /// Value of interrupting supply, separate from the price of the site.
    /// A production loss and a technology loss can describe the same unit.
    pub(crate) fn denial_value(&self, book: &Book) -> i32 {
        if !self.enemy
            || !building(self.object)
            || self.object.hp == Some(0)
            || !self.acceptable_blast()
        {
            return 0;
        }
        let marginal = self.technology.max(self.disruption.denial);
        match book.kind(self.object.code) {
            Kind::Power if self.would_cut_power => self.disruption.adjustment.max(marginal),
            Kind::Factory | Kind::Radar | Kind::Lab | Kind::Superweapon | Kind::Other => marginal,
            _ => 0,
        }
    }
    pub fn priority(self) -> i32 {
        let fraction = self.object.hp.unwrap_or(100).max(5);
        ((self.value + self.chain).clamp(-20000, 100000) * 125 / (fraction + 25) + self.danger * 3)
            .clamp(-100000, 500000)
    }
    pub fn center(self) -> Cell {
        self.object.pos
    }
}
#[derive(Default)]
struct Grid {
    supply: i32,
    consumption: i32,
    defense: i32,
    names: BTreeMap<String, usize>,
    capacity: i32,
}
impl Grid {
    fn has(&self, c: &str) -> bool {
        self.names.contains_key(c)
    }
    fn margin(&self) -> i32 {
        (self.supply - self.consumption).clamp(-1000000, 1000000)
    }
    fn cut(&self, generation: i32) -> bool {
        self.supply > 0
            && self.consumption > 0
            && self.margin() >= 0
            && self.margin() < generation
            && self.defense > 0
    }
    fn rebuilding(&self, c: &str, b: &Book) -> bool {
        // Faction rebuild rows stay curated in this batch: the depot partner
        // is not derivable from Kind/requires when a fixture omits UnitRepair.
        REBUILD.iter().any(|&(yard, factory, depot, mcv)| {
            if !b.permitted(mcv)
                || !b.requires(mcv, depot)
                || !b.requires(mcv, factory)
                || !self.has(factory)
            {
                return false;
            }
            if c == depot {
                return !self.has(yard) && !self.has(mcv) && self.names[c] == 1;
            }
            c == factory && !self.has(yard) && self.has(depot) && self.names[c] == 1
        })
    }
}
pub struct Intel<'a> {
    pub directive: crate::campaign::Directive,
    pub knowledge: crate::memory::Knowledge,
    pub influence: crate::navigation::Influence,
    /// Quantized, unlabelled points. Nearby points influence search order only.
    pub projectiles: Vec<Cell>,
    pub lurker: crate::lurker::Advice,
    /// Groups of robots were lost on the other shore.
    pub repelled: bool,
    /// Whether a group of robots can take the other shore, once one was there.
    pub shore: Option<bool>,
    /// No carrier gets within reach of an enemy house.
    pub becalmed: bool,
    /// Enemy riflemen that were seen together lately.
    pub crowd: usize,
    pub timers: usize,
    pub targets: Vec<Target<'a>>,
    index: BTreeMap<&'a str, usize>,
    grids: BTreeMap<&'a str, Grid>,
    pub objective: Option<Cell>,
}
impl<'a> Intel<'a> {
    pub fn ground_cost(&self, p: Cell) -> Option<i32> {
        if self.knowledge.hazards.iter().any(|h| h.contains(p)) {
            return None;
        }
        self.influence.ground(p)
    }

    pub fn pressure(&self, p: Cell) -> i32 {
        self.projectiles
            .iter()
            .filter(|q| p.d(**q) <= 4)
            .take(4)
            .count() as i32
    }
    pub fn by_id(&self, id: &str) -> Option<Target<'a>> {
        self.index.get(id).map(|&i| self.targets[i])
    }
    pub fn margin(&self, t: Target) -> i32 {
        self.grids
            .get(owner(t.object))
            .map_or(0, |g| g.margin().max(0))
    }
    pub fn read(w: &World<'a>, book: &Book, policy: Policy) -> Self {
        let projectiles = list(w.view, "enemyProjectiles")
            .iter()
            .take(2048)
            .filter_map(|v| {
                let coord = |k| {
                    num(v, k)
                        .filter(|x| (0..512 * SCALE).contains(x) && x % 16 == 0)
                        .map(|x| x / SCALE)
                };
                if num(v, "z")? % 16 != 0 {
                    return None;
                }
                Some(Cell(coord("x")?, coord("y")?))
            })
            .collect();
        let timers = list(w.view, "enemySuperweaponTimers")
            .iter()
            .take(128)
            .filter_map(|v| {
                let player = text(v, "player");
                let code = text(v, "type");
                let seconds = num(v, "displaySecondsRemaining")?;
                (!player.is_empty() && valid(code) && seconds >= 0)
                    .then_some((player, code, seconds))
            })
            .collect::<Vec<_>>();
        let mut targets = Vec::new();
        let mut index = BTreeMap::new();
        let mut grids: BTreeMap<&str, Grid> = BTreeMap::new();
        for &o in w.targets.values() {
            let enemy = w.enemy(o.id);
            if !enemy && !TECH.contains(&o.code) {
                continue;
            }
            let mut s = book.profile(o);
            if enemy && policy.knobs.on("hostile-bunkers") {
                s = garrisoned(book, s);
            }
            let danger = threat(s);
            let grid = grids.entry(owner(o)).or_default();
            if enemy {
                *grid.names.entry(o.code.to_owned()).or_default() += 1;
                if building(o) || s.building {
                    grid.supply += output(s, o).max(0);
                    grid.consumption += (-s.power).max(0);
                    if s.powered {
                        grid.defense = (grid.defense + price(s)).min(100000);
                    }
                    if book.kind(o.code) == Kind::Factory {
                        grid.capacity += 1;
                    }
                }
            }
            index.insert(o.id, targets.len());
            targets.push(Target {
                disruption: Default::default(),
                technology: 0,
                object: o,
                stats: s,
                enemy,
                danger,
                value: if s.building {
                    price(s)
                } else {
                    crate::valuation::strength(s, 100)
                },
                would_cut_power: false,
                chain: 0,
                miner: book.has_role(o.code, Role::Miner),
            });
        }
        let allies = w
            .bases
            .iter()
            .chain(&w.units)
            .map(|&o| (o, book.profile(o)))
            .collect::<Vec<_>>();
        for i in 0..targets.len() {
            let t = targets[i];
            let o = t.object;
            let c = o.code;
            let g = &grids[owner(o)];
            let mut extra = 0;
            if t.enemy {
                if g.rebuilding(c, book) {
                    extra += 2050;
                }
                if book.kind(c) == Kind::Superweapon {
                    extra += if policy.superweapons { 2100 } else { 700 };
                }
                // Zero is a display bucket, never a readiness signal. Do not transfer a
                // countdown to another owner, a hidden structure or an unrelated launcher.
                if (building(o) || t.stats.building)
                    && let Some(left) = timers
                        .iter()
                        .filter(|&&(p, k, _)| p == owner(o) && book.supports(c, k))
                        .map(|x| x.2)
                        .min()
                {
                    extra += (120 - left.min(120)) * 25;
                }
                if book.kind(c) == Kind::ConYard {
                    let can_rebuild = REBUILD.iter().any(|&(y, f, d, m)| {
                        c == y
                            && (g.has(m)
                                || g.has(f)
                                    && g.has(d)
                                    && book.permitted(m)
                                    && book.requires(m, f)
                                    && book.requires(m, d))
                    });
                    extra += if can_rebuild { 850 } else { 250 };
                }
                if !policy.knobs.on("technology")
                    && book.kind(c) == Kind::Lab
                    && policy.superweapons
                    && !book
                        .codes_of_kind(Kind::Superweapon)
                        .iter()
                        .any(|k| g.has(k))
                {
                    extra += 1850;
                }
                if book.kind(c) == Kind::Factory {
                    extra += 1550 / g.capacity.max(1);
                }
                use crate::options::Focus;
                let prefer = match policy.focus {
                    Focus::Power => t.stats.power > 0,
                    Focus::Oil => book.kind(c) == Kind::Oil,
                    Focus::Factory => book.kind(c) == Kind::Factory,
                    Focus::Yard => book.kind(c) == Kind::ConYard,
                    Focus::Refinery => book.kind(c) == Kind::Refinery,
                    Focus::Adaptive => false,
                };
                if prefer {
                    extra += 4800;
                }
                if book.kind(c) == Kind::Barracks {
                    extra += if g.capacity == 0 { 850 } else { 350 };
                }
                if matches!(book.kind(c), Kind::Refinery | Kind::Oil)
                    || book.has_role(c, Role::Miner)
                {
                    extra += match policy.style {
                        Style::Economy | Style::Control => 1250,
                        _ => 760,
                    };
                }
                if t.stats.power > 0 && g.cut(output(t.stats, o)) {
                    extra += g.defense.min(6500) * 3 / 4;
                    targets[i].would_cut_power = true;
                }
                if !building(o) && o.pos.d(w.home) < 225 {
                    extra += 1100;
                }
                if t.danger > 0 && o.pos.d(w.home) < 81 {
                    extra += 750;
                }
            } else {
                extra = -t.value;
            }
            if t.stats.explodes && t.stats.death.radius > 0 {
                let collateral = |a: Object, s: Stats| {
                    let d = point(o.pos).distance(point(a.pos));
                    let damage = t.stats.blast(&s).at(d);
                    let hp = s.hp(a);
                    let lost = i64::from(damage.min(hp));
                    let value = i64::from(crate::valuation::strength(s, 100));
                    (value * lost / i64::from(s.full.max(1))) as i32
                };
                let mut chain = 0i64;
                for (j, other) in targets.iter().enumerate() {
                    if i != j && other.enemy {
                        chain += i64::from(collateral(other.object, other.stats));
                    }
                }
                for &(a, s) in &allies {
                    chain -= 2 * i64::from(collateral(a, s));
                }
                for o in list(w.view, "allies") {
                    if let Some(p) = Cell::at(o)
                        && point(p).distance(point(t.center())) <= t.stats.death.radius
                    {
                        chain -= 1000;
                    }
                }
                targets[i].chain = chain.clamp(-20000, 20000) as i32;
            }
            targets[i].value = (t.value + extra).clamp(0, 100000);
        }
        let objective = targets
            .iter()
            .filter(|t| t.enemy && (building(t.object) || t.stats.building))
            .max_by_key(|t| t.priority())
            .map(|t| t.center());
        Self {
            targets,
            index,
            grids,
            influence: Default::default(),
            objective,
            knowledge: Default::default(),
            directive: Default::default(),
            projectiles,
            lurker: Default::default(),
            repelled: false,
            shore: None,
            becalmed: false,
            crowd: 0,
            timers: timers.len(),
        }
    }
}
