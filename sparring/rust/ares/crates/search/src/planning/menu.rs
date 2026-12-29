//! Compact action vectors always index a current, caller-supplied legal menu.
//! Non-critical actors retain their five individual scripts. A fixed squad
//! root can use other legal steps only as a whole, never as solo variations.
use super::{
    evidence::{Ability, Evidence},
    formation::{self, Pair},
    memory,
};
use crate::{Act, Battle, MAX_FRIENDS, SCALE, strategy::priority};
use std::cmp::Reverse;

pub(super) type Codes = [u8; MAX_FRIENDS];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Path {
    pub root: Codes,
    pub next: Codes,
    pub later: Codes,
}
impl Path {
    /// Ground vehicles cannot occupy one destination simultaneously. Ignore
    /// infantry, aircraft and a shared attack target. Current observations
    /// identify the applicable vehicles via the drive table.
    pub fn conflicts(self, e: &Evidence) -> bool {
        if e.vehicles.count_ones() < 2 {
            return false;
        }
        let conflict = |codes: Codes| {
            let mut moving = e.vehicles & !e.flying;
            let mut seen = 0u64;
            while moving != 0 {
                let i = moving.trailing_zeros() as usize;
                moving &= moving - 1;
                let act = e.b.menus[i].legal[codes[i] as usize];
                if !matches!(act, Act::Move(_)) {
                    continue;
                }
                let mut peers = seen;
                while peers != 0 {
                    let j = peers.trailing_zeros() as usize;
                    peers &= peers - 1;
                    if act == e.b.menus[j].legal[codes[j] as usize] {
                        return true;
                    }
                }
                seen |= 1 << i;
            }
            false
        };
        conflict(self.root)
            || self.next != self.root && conflict(self.next)
            || self.later != self.next && self.later != self.root && conflict(self.later)
    }
    pub fn constant(v: Codes) -> Self {
        Self {
            root: v,
            next: v,
            later: v,
        }
    }
    pub fn depth(self) -> usize {
        if self.next != self.later {
            3
        } else if self.next != self.root {
            2
        } else {
            1
        }
    }
}

pub(super) fn decode(b: &Battle, code: Codes) -> Vec<Act> {
    b.menus
        .iter()
        .zip(code)
        .map(|(m, c)| m.legal[c as usize])
        .collect()
}

pub(super) struct Book {
    pub scripts: [Codes; 5],
    pub choices: Vec<Vec<u8>>,
    pub rank: Vec<usize>,
    pub free: Vec<usize>,
    pub warm: Path,
    pub rebound: u64,
    pub continued: u64,
    sustained: Codes,
    pub active: u64,
    pub pairs: Vec<Pair>,
}

fn safe(e: &Evidence, i: usize, act: Act) -> bool {
    if !e.controller(i) {
        return true;
    }
    let b = e.b;
    let a = b.actors[i];
    match act {
        Act::Guard => true,
        Act::Cross(..) => false,
        Act::Pursue(j) => {
            let Some(Ability::Control(c)) = e.ability(i, j) else {
                return false;
            };
            let full =
                e.initial.iter().filter(|r| r.controller == i).count() >= usize::from(c.capacity);
            !full
                && a.pos.distance(b.actors[j].pos) <= c.range
                && e.initial.iter().all(|r| r.subject != i)
        }
        Act::Move(to) => {
            let armed = |j: usize| e.targets[j] & (1u64 << i) != 0;
            let known = (b.friendly..e.n).any(armed);
            let threats = (b.friendly..e.n).filter(|&j| !known || armed(j));
            let d = threats
                .clone()
                .map(|j| a.pos.distance(b.actors[j].pos) - e.reach(j, i, b.hit(j, i)))
                .min()
                .unwrap_or(0);
            // Check the complete path, including a fast move whose two
            // endpoints are safe but which passes through incoming fire.
            let clear = threats.into_iter().all(|j| {
                let at = b.actors[j].pos;
                let safe_gap = (d + e.reach(j, i, b.hit(j, i))).max(0);
                !formation::intersects(a.pos, to, at, at, safe_gap)
            });
            let end = a.pos.toward(to, a.speed * 16);
            clear
                && e.initial.iter().all(|r| {
                    r.controller != i
                        || r.limit == 0
                        || end.distance(b.actors[r.subject].pos) <= r.limit
                })
        }
    }
}

fn canonical(b: &Battle, i: usize, act: Act) -> u8 {
    b.menus[i]
        .legal
        .iter()
        .position(|&a| a == act)
        .expect("validated legal menu") as u8
}

fn rank_value(e: &Evidence, i: usize) -> i64 {
    let mut best = 0;
    for j in e.b.friendly..e.n {
        if e.ability(i, j).is_some() {
            best = best.max(i64::from(e.b.actors[j].value));
        }
        if e.clock(i, j).is_some() {
            best = best.max(i64::from(e.b.actors[j].value) / 4);
        }
    }
    let survival = if e.controller(i) {
        i64::from(e.b.actors[i].value)
    } else {
        0
    };
    priority(e.b, i) + best + survival
}

impl Book {
    /// Fix collisions in the very first seed as well. A small budget may
    /// never evaluate another root. Use only safe choices already admitted
    /// by the portfolio and the declared free-actor budget.
    pub fn seed(&self, e: &Evidence) -> Option<Codes> {
        let mut result = self.scripts[0];
        let mut assigned = 0;
        let schedulable = e.vehicles & !e.flying;
        for &i in &self.rank {
            if schedulable & (1u64 << i) == 0 {
                continue;
            }
            let mut visited = 0;
            if !self.place(e.b, i, assigned, &mut visited, &mut result) {
                return None;
            }
            assigned |= 1u64 << i;
        }
        Some(result)
    }
    fn place(
        &self,
        b: &Battle,
        i: usize,
        assigned: u64,
        visited: &mut u64,
        out: &mut Codes,
    ) -> bool {
        if *visited & (1 << i) != 0 {
            return false;
        }
        *visited |= 1 << i;
        // Use a vacant alternative before displacing an actor earlier in
        // the priority order. On the second pass search an augmenting path.
        // Only successful paths write assignments. Each actor is visited
        // at most once per insertion, even when all available lanes are full.
        for displace in [false, true] {
            for &k in &self.choices[i] {
                if assigned & (1u64 << i) != 0 && k == out[i] {
                    continue;
                }
                let action = b.menus[i].legal[k as usize];
                let mut peers = assigned & !(1u64 << i);
                let mut conflict = None;
                if matches!(action, Act::Move(_)) {
                    while peers != 0 {
                        let j = peers.trailing_zeros() as usize;
                        peers &= peers - 1;
                        if action == b.menus[j].legal[out[j] as usize] {
                            conflict = Some(j);
                            break;
                        }
                    }
                }
                if let Some(j) = conflict
                    && (!displace || !self.place(b, j, assigned, visited, out))
                {
                    continue;
                }
                out[i] = k;
                return true;
            }
        }
        false
    }

    pub fn new(e: &Evidence, free_count: usize) -> Result<Self, &'static str> {
        let b = e.b;
        let mut scripts = [[0; MAX_FRIENDS]; 5];
        let mut rank: Vec<_> = (0..b.menus.len()).collect();
        rank.sort_by_cached_key(|&i| Reverse(rank_value(e, i)));
        let mut choices = Vec::with_capacity(rank.len());
        let mut extra = Vec::with_capacity(rank.len());
        for (i, menu) in b.menus.iter().enumerate() {
            let mut labels = Vec::with_capacity(5);
            for &a in &menu.scripts {
                if safe(e, i, a) {
                    let code = canonical(b, i, a);
                    if !labels.contains(&code) {
                        labels.push(code);
                    }
                }
            }
            let mut novel = Vec::new();
            for (k, &act) in menu.legal.iter().enumerate() {
                if !labels.contains(&(k as u8))
                    && !menu.legal[..k].contains(&act)
                    && safe(e, i, act)
                {
                    novel.push(k as u8);
                }
            }
            let Some(&fallback) = labels.first().or_else(|| novel.first()) else {
                return Err("no safe controller order");
            };
            for (out, a) in scripts.iter_mut().zip(menu.scripts) {
                let c = canonical(b, i, a);
                out[i] = if labels.contains(&c) { c } else { fallback };
            }
            choices.push(labels);
            extra.push(novel);
        }
        // Reserve a free slot if all scripts were unsafe. Never spend an
        // unreported free action or silently allow a controller to chase.
        let mut free = rank
            .iter()
            .copied()
            .filter(|&i| choices[i].is_empty())
            .collect::<Vec<_>>();
        if free.len() > free_count {
            return Err("unsafe script portfolio");
        }
        let mut pairs = formation::candidates(e, &choices, &extra);
        for p in &pairs {
            let mut required = free.clone();
            for (i, cmd) in [(p.front, p.fall_back), (p.reserve, p.step_up)] {
                if !choices[i].contains(&cmd) && !required.contains(&i) {
                    required.push(i);
                }
            }
            // Reserve both positions together only if the entire move fits.
            if required.len() <= free_count {
                free = required;
                break;
            }
        }
        for &i in &rank {
            if free.len() == free_count {
                break;
            }
            if extra[i].is_empty() || free.contains(&i) {
                continue;
            }
            if b.menus[i].legal.iter().any(|a| matches!(a, Act::Cross(..))) {
                free.push(i);
            }
        }
        for &i in &rank {
            if free.len() == free_count {
                break;
            }
            if !extra[i].is_empty() && !free.contains(&i) {
                free.push(i);
            }
        }
        // Reserving a pair may change the expanded set, but it must not
        // silently reorder identical sets between treatment and control.
        let mut priorities = [0usize; MAX_FRIENDS];
        for (k, &i) in rank.iter().enumerate() {
            priorities[i] = k;
        }
        free.sort_by_key(|&i| priorities[i]);
        for &i in &free {
            choices[i].append(&mut extra[i]);
        }
        pairs.retain(|p| {
            choices[p.front].contains(&p.fall_back) && choices[p.reserve].contains(&p.step_up)
        });
        let mut warm = Path::constant(scripts[0]);
        let mut rebound = 0;
        let mut continued = 0;
        for (i, q) in choices.iter().enumerate() {
            let Some((act, following)) = memory::rebind(b, e.c, i) else {
                continue;
            };
            let slot = canonical(b, i, act);
            if !q.contains(&slot) {
                continue;
            }
            warm.root[i] = slot;
            rebound |= 1 << i;
            let after = following
                .map(|a| canonical(b, i, a))
                .filter(|k| e.c.multistep && e.c.shift && q.contains(k))
                .unwrap_or(slot);
            warm.next[i] = after;
            warm.later[i] = after;
            if after != slot {
                continued |= 1 << i;
            }
        }
        // Count a continuing order only in the legal, filtered portfolio.
        // Reusing Pursue preserves that target in later search steps without
        // inventing a second label or inflating the search budget.
        let mut sustained = [0; MAX_FRIENDS];
        let mut active = 0;
        let mut seen = 0;
        if e.c.sustained.len() <= b.menus.len() {
            for &(i, j) in &e.c.sustained {
                let Some(q) = choices.get(i) else { continue };
                let mask = 1u64 << i;
                if seen & mask != 0 {
                    active &= !mask;
                    continue;
                }
                seen |= mask;
                if (b.friendly..e.n).contains(&j)
                    && b.hits[i * e.n + j].damage > 0
                    && !b.hits[i * e.n + j].suicide
                    && e.ability(i, j).is_none()
                    && let Some(&cmd) = q
                        .iter()
                        .find(|&&k| b.menus[i].legal[k as usize] == Act::Pursue(j))
                {
                    sustained[i] = cmd;
                    active |= mask;
                }
            }
        }
        Ok(Self {
            scripts,
            choices,
            rank,
            free,
            warm,
            rebound,
            continued,
            sustained,
            active,
            pairs,
        })
    }

    pub fn retained(&self, p: Path) -> u32 {
        let mut active = self.active;
        let mut matched = 0;
        while active != 0 {
            let i = active.trailing_zeros() as usize;
            active &= active - 1;
            matched += u32::from(p.root[i] == self.sustained[i]);
        }
        matched
    }

    /// Tie-break on equivalent exchanges only. Never reward a predictable
    /// action in the damage model, or penalize abandoning it under new fire.
    pub fn affinity(&self, p: Path) -> (u32, u32) {
        let mut mask = self.rebound;
        let mut kept = (0, 0);
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            if p.root[i] == self.warm.root[i] {
                kept.0 += 1;
                kept.1 +=
                    u32::from(self.continued & (1 << i) != 0 && p.next[i] == self.warm.next[i]);
            }
        }
        kept
    }
}

pub(super) fn cap(e: &Evidence, max: usize) -> usize {
    if !e.c.adaptive {
        return max;
    }
    // Work is dominated by 8 temporal slices of candidate acquisition plus
    // area effects. The absolute node limit always wins over the heuristic.
    let entries = e
        .auto
        .iter()
        .map(|m| m.count_ones() as usize)
        .sum::<usize>();
    let splash =
        e.b.hits
            .iter()
            .filter(|h| h.splash > 0 || h.suicide)
            .count();
    // Delayed volleys add an impact queue and a second damage pass. A
    // scene may have many eligible pairs but only one target per attacker.
    let flight = (e.c.flight.len() / 3).min(e.n * 8) + e.incoming.len();
    let estimate = (e.n * 8 + entries + splash + flight) * e.replies.len();
    // Scale the work share with the caller's split. Four simultaneous scenes
    // must not each receive a full turn's CPU allowance.
    // At 96 requested nodes leave a crowded scene enough room for a
    // continuation and the late pair pass (18 nodes). Beyond 192 buy
    // extra work at a quarter rate to bound 4096-node stress cases. The
    // estimate throttles simulation work, never the legal menu itself.
    let work = if e.c.scale {
        max.min(192) * 1_840 + max.saturating_sub(192) * 460
    } else {
        max.min(192) * 920
    };
    let room = work / estimate.max(1);
    let stake =
        e.b.actors
            .iter()
            .filter(|a| a.hp * 3 < a.full || a.urgency > 0)
            .count();
    let minimum = if flight == 0 { 7 } else { 6 };
    max.min((room + (room * stake.min(4) / 32).min(8)).max(minimum))
}

pub(super) fn movement(e: &Evidence, i: usize, k: u8) -> i64 {
    let a = e.b.actors[i];
    let to = match e.b.menus[i].legal[k as usize] {
        Act::Move(p) => a.pos.toward(p, a.speed * 16),
        Act::Guard => a.pos,
        _ => return i64::MIN,
    };
    let mut least = i32::MAX;
    for j in e.b.friendly..e.n {
        if e.targets[j] & (1u64 << i) == 0 {
            continue;
        }
        least = least.min(to.distance(e.b.actors[j].pos) - e.reach(j, i, e.b.hit(j, i)));
    }
    if least == i32::MAX {
        return if to == a.pos { 0 } else { -1 };
    }
    let goal = e.b.goal.map_or(0, |g| a.pos.distance(g) - to.distance(g));
    i64::from(least.clamp(-16 * SCALE, 16 * SCALE)) * 8 + i64::from(goal)
}
