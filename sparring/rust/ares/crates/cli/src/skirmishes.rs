//! Deterministic allocation for the offered contacts of one observation.
//! No cross-step identity claims. Unselected contacts remain under their script.
use crate::world::Cell;
use ares_search::{Algorithm, Budget, Hit, MAX_FRIENDS, SCALE};
use ares_tasks::Actor;
use std::{cmp::Reverse, collections::BTreeSet};

pub const MAX_CONTACTS: usize = 256;
const MAX_SCENES: usize = 4;
// Enough room for a five-script seed and at least one refinement in each half.
const MIN_SPLIT: usize = 12;

#[derive(Clone, Copy, Debug)]
pub struct Contact<'a> {
    pub actor: Actor,
    pub pos: Cell,
    pub target: &'a str,
    pub aim: Cell,
    pub hit: Hit,
    pub special: bool,
    pub speed: i32,
    pub ready: i32,
    pub urgency: i32,
    pub value: i32,
    pub choices: usize,
    pub protect: bool,
}

#[derive(Debug)]
pub struct Scene {
    pub center: Cell,
    /// Input indices. The first actor owns the center.
    pub slots: Vec<usize>,
    pub budget: Budget,
}

fn valid(c: Contact) -> bool {
    let on_map = |Cell(x, y)| (0..512).contains(&x) && (0..512).contains(&y);
    !c.target.is_empty()
        && c.target.len() <= 96
        && (c.hit.damage > 0 || c.special)
        && c.hit.range >= c.hit.min.max(0)
        && c.choices > 0
        && on_map(c.pos)
        && on_map(c.aim)
        && c.pos.d(c.aim) <= 400
}

// ETA to a usable range band. Approach and cooldown can overlap. This is a
// ranking prior; it does not assert passability, line of sight or a future hit.
fn rank(c: Contact) -> i32 {
    let d = (i64::from(c.pos.d(c.aim)) * i64::from(SCALE).pow(2)).isqrt() as i32;
    let gap = (d - c.hit.range).max(c.hit.min.max(0) - d).max(0);
    let travel = if gap > 0 && c.speed <= 0 {
        i32::MAX
    } else {
        gap / c.speed.max(1) + i32::from(gap % c.speed.max(1) != 0)
    };
    let eta = travel.max(c.ready);
    // Eight 16-frame rollout steps. A distant reserve cannot outrank an
    // immediate encounter just because its eventual target costs more.
    let contact = match eta {
        ..=16 => 160,
        17..=48 => 120,
        49..=112 => 65,
        _ => 0,
    };
    contact
        + 120 * i32::from(c.protect)
        + 32 * c.urgency.clamp(0, 4)
        + c.value.clamp(0, 10_000) / 100
        + 5 * c.choices.min(8) as i32
}

fn distribute(scenes: &mut [Scene], weights: &[usize], budget: Budget) {
    let total = weights.iter().sum::<usize>();
    let base = (budget.nodes / scenes.len()).min(MIN_SPLIT);
    let spare = budget.nodes - base * scenes.len();
    let mut remainder = [0; MAX_SCENES];
    let mut left = spare;
    for (i, s) in scenes.iter_mut().enumerate() {
        let scaled = spare * weights[i];
        s.budget.nodes = base + scaled / total;
        remainder[i] = scaled % total;
        left -= scaled / total;
        s.budget.free = 0;
    }
    // Largest remainders, then the earlier anchor. At most three extra nodes.
    for _ in 0..left {
        let i = (0..scenes.len())
            .max_by_key(|&i| (remainder[i], Reverse(i)))
            .unwrap();
        scenes[i].budget.nodes += 1;
        remainder[i] = 0;
    }
    if budget.algorithm != Algorithm::Asymmetric {
        return;
    }
    // Give each eligible engagement a first expansion before adding a second.
    for _ in 0..budget.free {
        let Some(i) = (0..scenes.len())
            .filter(|&i| {
                let s = &scenes[i];
                s.budget.free < s.slots.len().min(s.budget.nodes / 2)
            })
            .max_by_key(|&i| {
                let free = scenes[i].budget.free;
                (free == 0, weights[i] / (free + 1), Reverse(i))
            })
        else {
            break;
        };
        scenes[i].budget.free += 1;
    }
}

/// A completed search can return unspent admissions. Work pruned by
/// adaptive scaling was never affordable and cannot be lent to another
/// front. The allowance is local to this one observation.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Unspent {
    pub nodes: usize,
    pub free: usize,
}

impl Unspent {
    pub fn after(b: Budget, cap: usize, used: usize, actors: usize) -> Self {
        if b.algorithm != Algorithm::Asymmetric || cap > b.nodes || used > cap || actors > b.free {
            return Self::default();
        }
        Self {
            nodes: cap - used,
            free: b.free - actors,
        }
    }

    pub fn lend(self, scenes: &mut [Scene]) -> Self {
        let Some((_, s)) = scenes
            .iter_mut()
            .enumerate()
            .filter(|(_, s)| !s.slots.is_empty() && s.budget.algorithm == Algorithm::Asymmetric)
            .max_by_key(|(i, s)| (s.budget.nodes, s.slots.len(), Reverse(*i)))
        else {
            return Self::default();
        };
        let nodes = self.nodes.min(4096_usize.saturating_sub(s.budget.nodes));
        s.budget.nodes += nodes;
        let limit = s.slots.len().min(8).min(s.budget.nodes / 2);
        let free = self.free.min(limit.saturating_sub(s.budget.free));
        s.budget.free += free;
        Self { nodes, free }
    }
}

/// Bounded sort and at most four scans. Each friendly and each first-choice
/// target belongs to at most one scene, including when a focus group overflows.
pub fn allocate(input: &[Contact], budget: Budget) -> Vec<Scene> {
    if budget.nodes == 0
        || budget.nodes > 4096
        || budget.free > 8
        || budget.algorithm == Algorithm::Script
    {
        return Vec::new();
    }
    let mut order: Vec<_> = input
        .iter()
        .copied()
        .take(MAX_CONTACTS)
        .enumerate()
        .filter(|&(_, c)| valid(c))
        .map(|(i, c)| (Reverse(rank(c)), c.actor, c.target, c.aim, i))
        .collect();
    order.sort_unstable();
    let mut actors = BTreeSet::new();
    order.retain(|row| actors.insert(row.1));
    let mut used = BTreeSet::new();
    let mut scenes: Vec<Scene> = Vec::new();
    let mut weights = Vec::new();
    let limit = (budget.nodes / MIN_SPLIT).clamp(1, MAX_SCENES);
    while scenes.len() < limit {
        let Some(anchor) = order
            .iter()
            .find(|row| !used.contains(row.2) && scenes.iter().all(|s| s.center.d(row.3) > 144))
        else {
            break;
        };
        let center = anchor.3;
        let mut slots = Vec::new();
        let mut weight = 0;
        let mut back = false;
        let mut front = false;
        let mut targets = BTreeSet::new();
        for &(Reverse(score), _, target, aim, i) in
            std::iter::once(anchor).chain(order.iter().filter(|row| row.4 != anchor.4))
        {
            let c = input[i];
            if used.contains(target) || aim.d(center) > 144 || c.pos.d(center) > 400 {
                continue;
            }
            targets.insert(target);
            weight += if slots.is_empty() {
                score as usize
            } else {
                score as usize / 5
            };
            // Nearby mixed-range formations have additional maneuver choices.
            back |= c.hit.range >= 8 * SCALE;
            front |= c.hit.range < 8 * SCALE;
            slots.push(i);
            if slots.len() == MAX_FRIENDS {
                break;
            }
        }
        used.extend(targets.iter().copied());
        weights.push(weight + 24 * targets.len() + 48 * usize::from(back && front));
        scenes.push(Scene {
            center,
            slots,
            budget,
        });
    }
    if !scenes.is_empty() {
        distribute(&mut scenes, &weights, budget);
    }
    scenes
}

#[cfg(test)]
mod tests;
