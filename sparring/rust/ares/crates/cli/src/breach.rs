//! Bounded, two-objective evaluator for one already identified local group.
//! Inputs are indexed by this observation only. No orders or target discovery.
use crate::world::Cell;

pub const MAX_UNITS: usize = 8;
pub const MAX_SITES: usize = 8;
pub const MAX_GUARDS: usize = 128;
const LIMIT: i32 = 720;

#[derive(Clone, Copy, Debug, Default)]
pub struct Unit {
    pub hp: i32,
    pub value: i32,
    pub speed: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Fire {
    pub damage: i32,
    pub reload: i32,
    pub ready: i32,
    pub range: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Yard,
    Factory,
    Barracks,
    Power,
    Oil,
    Defense,
    #[default]
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub pos: Cell,
    pub hp: i32,
    pub full: i32,
    pub value: i32,
    pub denial: i32,
    pub kind: Kind,
    pub last: bool,
    pub terminal: bool,
    pub repair: i32,
    pub engineer: Option<i32>,
    pub bunker: Option<Fire>,
    /// Follow-on value unlocked by destroying this site, used when no explicit
    /// second target is modeled. Never added together with a chosen next site.
    pub unlock: i32,
}
impl Default for Site {
    fn default() -> Self {
        Self {
            pos: Cell(0, 0),
            hp: 0,
            full: 0,
            value: 0,
            denial: 0,
            kind: Kind::Other,
            last: false,
            terminal: false,
            repair: 0,
            engineer: None,
            bunker: None,
            unlock: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Guard {
    /// 0: observed, 1: both stress cases, 2: reserve case only.
    pub min_case: usize,
    pub site: usize,
    pub unit: usize,
    pub id: usize,
    pub fire: Fire,
    pub source: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub first: Option<usize>,
    pub next: Option<usize>,
    pub score: i32,
    pub eta: i32,
    pub loss: i32,
    pub survivors: usize,
    pub risk: i32,
    pub score_by_case: [i32; 3],
}

const NEVER: i32 = 1_000_000;
const MAX_EVENTS: usize = 128;
impl Fire {
    fn usable(self) -> bool {
        self.damage > 0
            && self.damage <= 100_000
            && (1..=10000).contains(&self.reload)
            && (0..=LIMIT).contains(&self.ready)
            && (0..=128 * 256).contains(&self.range)
    }
}

#[derive(Clone, Copy)]
struct State {
    time: i32,
    hp: [i32; MAX_UNITS],
    next: [i32; MAX_UNITS],
    replies: [i32; MAX_GUARDS],
    score: i32,
    success: bool,
}
impl State {
    fn loss(&self, units: &[Unit]) -> i32 {
        units
            .iter()
            .zip(self.hp)
            .map(|(u, hp)| {
                if hp == 0 {
                    u.value
                } else {
                    (i64::from(u.value) * i64::from(u.hp - hp) * 2 / (i64::from(u.hp) * 5)) as i32
                }
            })
            .sum()
    }
    fn alive(&self) -> usize {
        self.hp.iter().filter(|&&h| h > 0).count()
    }
}

struct Reply {
    id: usize,
    source: Option<usize>,
    min_case: usize,
    earliest: i32,
    mask: u8,
    vs: [Fire; MAX_UNITS],
}

struct Model<'a> {
    units: &'a [Unit],
    sites: &'a [Site],
    fire: &'a [Fire],
    replies: [Vec<Reply>; MAX_SITES],
}

impl Model<'_> {
    fn valid(&self) -> bool {
        let n = self.units.len();
        let m = self.sites.len();
        n > 0
            && n <= MAX_UNITS
            && m > 0
            && m <= MAX_SITES
            && self.fire.len() == n * m
            && self.units.iter().all(|u| {
                (1..=100_000).contains(&u.hp)
                    && (0..=100_000).contains(&u.value)
                    && (0..=255).contains(&u.speed)
            })
            && self.sites.iter().all(|s| {
                (0..512).contains(&s.pos.0)
                    && (0..512).contains(&s.pos.1)
                    && (1..=100_000).contains(&s.full)
                    && (1..=s.full).contains(&s.hp)
            })
    }

    // A defender may have one row per victim and per approach. Its cooldown
    // belongs to the defender, not to a row. Compact by ID in stable order.
    fn prepare(&mut self, guards: &[Guard]) -> bool {
        if guards.len() > MAX_GUARDS || !self.valid() {
            return false;
        }
        let mut ids = guards.iter().map(|g| g.id).collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        let mut identity = [None; MAX_GUARDS];
        let mut earliest = [NEVER; MAX_GUARDS];
        for g in guards {
            if g.site >= self.sites.len()
                || g.unit >= self.units.len()
                || g.min_case > 2
                || g.source.is_some_and(|i| i >= self.sites.len())
            {
                return false;
            }
            let id = ids.binary_search(&g.id).unwrap();
            let attrs = (g.source, g.min_case);
            if identity[id].replace(attrs).is_some_and(|old| old != attrs) {
                return false;
            }
            if !g.fire.usable() {
                continue;
            }
            earliest[id] = earliest[id].min(g.fire.ready);
            let group = &mut self.replies[g.site];
            let i = group
                .binary_search_by_key(&id, |g| g.id)
                .unwrap_or_else(|i| {
                    group.insert(
                        i,
                        Reply {
                            id,
                            source: g.source,
                            min_case: g.min_case,
                            earliest: NEVER,
                            mask: 0,
                            vs: [Fire::default(); MAX_UNITS],
                        },
                    );
                    i
                });
            let row = &mut group[i].vs[g.unit];
            if row.usable()
                && (row.damage, row.ready, row.reload)
                    != (g.fire.damage, g.fire.ready, g.fire.reload)
            {
                return false;
            }
            *row = g.fire;
            group[i].mask |= 1 << g.unit;
        }
        for reply in self.replies.iter_mut().flatten() {
            reply.earliest = earliest[reply.id];
        }
        true
    }

    fn salvo(&self, unit: usize, site: usize) -> Fire {
        self.fire[unit * self.sites.len() + site]
    }

    fn scenarios(
        &self,
        before: &[State; 3],
        site: usize,
        previous: Option<usize>,
        unlock: bool,
    ) -> [State; 3] {
        let ordinary = self.attack(before[0], site, previous, 0, unlock);
        if !ordinary.success {
            return [ordinary; 3];
        }
        let applies = |case: usize, test: fn(Site) -> bool| {
            let active = |i: usize| {
                test(self.sites[i]) || self.replies[i].iter().any(|g| g.min_case == case)
            };
            active(site) || previous.is_some_and(active)
        };
        let repaired = if applies(1, |s| s.repair > 0 || s.engineer.is_some()) {
            self.attack(before[1], site, previous, 1, unlock)
        } else {
            ordinary
        };
        let reserve = if applies(2, |s| s.bunker.is_some()) {
            self.attack(before[2], site, previous, 2, unlock)
        } else {
            repaired
        };
        [ordinary, repaired, reserve]
    }

    // An unsuccessful second attack never earns the next structure's value.
    // Only the first two contacts of a path are simulated.
    fn attack(
        &self,
        mut z: State,
        site: usize,
        previous: Option<usize>,
        case: usize,
        unlock: bool,
    ) -> State {
        if !z.success {
            return z;
        }
        let target = self.sites[site];
        let start = z.time;
        let mut hp = target.hp;
        let mut due = [NEVER; MAX_UNITS];
        for (i, u) in self.units.iter().enumerate() {
            let hit = self.salvo(i, site);
            if z.hp[i] == 0 || !hit.usable() {
                continue;
            }
            let mut eta = z.next[i].max(hit.ready);
            if let Some(old) = previous {
                let d = (i64::from(self.sites[old].pos.d(target.pos)) * 256 * 256).isqrt() as i32;
                let gap = (d - hit.range).max(0);
                if gap > 0 && u.speed == 0 {
                    continue;
                }
                let travel = (gap + u.speed.max(1) - 1) / u.speed.max(1);
                eta = eta.max(start + 16 + travel);
            }
            due[i] = eta;
        }
        let mut spare = target.bunker.filter(|b| case == 2 && b.usable());
        let mut heal = target
            .engineer
            .filter(|&at| case >= 1 && (0..=LIMIT).contains(&at));
        let repair = if case >= 1 {
            target.repair.clamp(0, 100_000)
        } else {
            0
        };
        let mut last = 0;
        z.success = false;
        let initial_loss = z.loss(self.units);
        let mut scheduled = [(NEVER, 0); MAX_GUARDS];
        // Jump between volleys, not frames. Simultaneous fire is credited to
        // both sides. A missing defender arm is not an extra enemy shot.
        for _ in 0..MAX_EVENTS {
            let mut t = *due.iter().min().unwrap();
            if t > LIMIT {
                break;
            }
            for (k, g) in self.replies[site].iter().enumerate() {
                scheduled[k].0 = NEVER;
                // A destroyed static emplacement cannot fire again. Projected
                // reinforcements already available by that time stay in play.
                if g.min_case > case
                    || z.replies[g.id] > t
                    || (previous.is_some()
                        && previous == g.source
                        && (g.min_case == 0 || g.earliest > start))
                {
                    continue;
                }
                let mut best = None;
                let mut mask = g.mask;
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let h = g.vs[i];
                    if z.hp[i] <= 0 || h.ready > t {
                        continue;
                    }
                    let at = z.time.max(z.replies[g.id]).max(h.ready);
                    // First available threat, then a lethal shot or highest damage.
                    let key = (at, h.damage < z.hp[i], -h.damage, i);
                    if best.is_none_or(|old| key < old) {
                        best = Some(key)
                    }
                }
                if let Some((at, _, _, i)) = best {
                    scheduled[k] = (at, i);
                    t = t.min(at);
                }
            }
            if let Some(b) = spare {
                t = t.min(b.ready.max(z.time))
            }
            if heal.is_some_and(|at| at <= t) {
                hp = target.full;
                heal = None;
            }
            hp = (hp + repair * t / 100 - repair * last / 100).min(target.full);
            last = t;
            z.time = t;
            for (i, at) in due.iter_mut().enumerate() {
                if *at == t {
                    let h = self.salvo(i, site);
                    hp -= h.damage;
                    *at = t + h.reload;
                    z.next[i] = *at;
                }
            }
            for (k, g) in self.replies[site].iter().enumerate() {
                let (at, i) = scheduled[k];
                if at == t {
                    let shot = g.vs[i];
                    z.hp[i] = (z.hp[i] - shot.damage).max(0);
                    z.replies[g.id] = t + shot.reload;
                    if z.hp[i] == 0 {
                        due[i] = NEVER
                    }
                }
            }
            if let Some(b) = spare.as_mut()
                && b.ready <= t
            {
                if let Some(i) = z.hp.iter().position(|&h| h > 0) {
                    z.hp[i] = (z.hp[i] - b.damage).max(0);
                    if z.hp[i] == 0 {
                        due[i] = NEVER
                    }
                }
                b.ready = t + b.reload;
            }
            if hp <= 0 {
                z.success = true;
                break;
            }
        }
        let cost = z.loss(self.units) - initial_loss;
        let reward = if z.success {
            reward(target, z.time, unlock)
        } else {
            0
        };
        let discount = if previous.is_some() { 55 } else { 100 };
        z.score += reward * discount / 100 - cost - (z.time - start) / 2;
        if !z.success {
            z.score -= 120
        }
        if z.alive() == 0 && !(z.success && target.terminal) {
            z.score = z.score.min(-cost - 120);
            z.success = false;
        }
        z
    }
}

// Replacement price and a bounded opportunity estimate. Class priors serve
// only when larger measured denial is absent; they are never added together.
pub fn prior(kind: Kind, last: bool) -> i32 {
    match kind {
        Kind::Yard if last => 250,
        Kind::Factory if last => 1550,
        Kind::Barracks if last => 600,
        Kind::Factory | Kind::Yard => 180,
        Kind::Barracks => 90,
        Kind::Oil => 180,
        Kind::Defense => 220,
        Kind::Power | Kind::Other => 0,
    }
}

pub fn potential(site: Site) -> i32 {
    let value = site.value.clamp(0, 100_000);
    let option = prior(site.kind, site.last).max(site.denial.clamp(0, 6000));
    value + option
}

fn reward(site: Site, t: i32, unlock: bool) -> i32 {
    let mut value = potential(site);
    if unlock {
        value = value.saturating_add(site.unlock.clamp(0, 100_000));
    }
    value * 600 / (600 + t) + if site.terminal { 1_000_000 } else { 0 }
}

fn consider(
    best: &mut Choice,
    first: usize,
    next: Option<usize>,
    eta: i32,
    states: [State; 3],
    units: &[Unit],
) {
    if !states[0].success {
        return;
    }
    let [normal, repair, bunker] = states.map(|z| z.score);
    let score = (normal * 5 + repair * 3 + bunker * 2) / 10;
    if score <= 0 {
        return;
    }
    let risk = (normal - repair.min(bunker)).max(0);
    let loss = states[0].loss(units);
    if (score, -loss, -risk, -eta) > (best.score, -best.loss, -best.risk, -best.eta) {
        *best = Choice {
            first: Some(first),
            next,
            score,
            eta,
            loss,
            survivors: states[0].alive(),
            risk,
            score_by_case: [normal, repair, bunker],
        };
    }
}

/// Unit-major fire matrix. A None result for first means withdraw / no
/// warranted commitment. The caller owns retreat geometry and legal orders.
pub fn plan(units: &[Unit], targets: &[Site], fire: &[Fire], guards: &[Guard]) -> Choice {
    let mut m = Model {
        units,
        sites: targets,
        fire,
        replies: std::array::from_fn(|_| Vec::new()),
    };
    let mut best = Choice {
        survivors: units.iter().take(MAX_UNITS).filter(|u| u.hp > 0).count(),
        ..Choice::default()
    };
    if !m.prepare(guards) {
        return best;
    }
    let mut init = State {
        time: 0,
        hp: [0; MAX_UNITS],
        next: [0; MAX_UNITS],
        replies: [0; MAX_GUARDS],
        success: true,
        score: 0,
    };
    for (i, u) in units.iter().enumerate() {
        init.hp[i] = u.hp
    }
    for (i, target) in targets.iter().enumerate() {
        let initial = m.scenarios(&[init; 3], i, None, true);
        if !initial[0].success {
            continue;
        }
        let eta = initial[0].time;
        consider(&mut best, i, None, eta, initial, units);
        if target.terminal {
            continue;
        }
        // A modeled second target earns its own reward; do not also count the
        // generic follow-on unlock value on the first target.
        let base = if target.unlock > 0 {
            m.scenarios(&[init; 3], i, None, false)
        } else {
            initial
        };
        for j in 0..targets.len() {
            if i == j {
                continue;
            }
            let states = m.scenarios(&base, j, Some(i), true);
            consider(&mut best, i, Some(j), eta, states, units);
        }
    }
    best
}

#[cfg(test)]
mod tests;
