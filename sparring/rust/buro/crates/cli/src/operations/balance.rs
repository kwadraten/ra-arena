//! Forces on two sides, grouped by type, for the Lanchester model.
use crate::{
    ballistics,
    rules::Stats,
    strategic::{Target, point},
    world::{Cell, Object},
};
use buro_strategy::lanchester::{
    EngagementContext, ForceEntry, OPENING_FRAMES, evaluate, evaluate_with_survival,
};
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default)]
struct Rank {
    n: i32,
    hp: i32,
    weight: i32,
    lost_frames: u32,
}

#[derive(Clone, Default)]
pub(crate) struct Force {
    ranks: BTreeMap<String, (Stats, Rank)>,
}

/// Whether a type counts in a ground battle.
pub(crate) fn fights(s: &Stats) -> bool {
    s.body_known && !s.air && !s.naval && s.primary.base > 0
}

/// Closing and rearming overlap. The view supplies a readiness bit, not
/// a cooldown timer. Missing telemetry never implies an enemy is reloading.
fn opening<'a>(u: Object, s: &Stats, foes: impl Iterator<Item = (Cell, &'a Stats)>) -> u32 {
    foes.filter_map(|(at, defender)| {
        if !fights(defender) {
            return None;
        }
        let h = s.hit(defender);
        if h.damage <= 0 || h.range <= 0 {
            return None;
        }
        let d = point(u.pos).distance(point(at));
        let gap = (d - h.range).max(h.min - d).max(0);
        let travel = if gap > 0 && s.speed <= 0 {
            OPENING_FRAMES as i32
        } else {
            ballistics::approach_delay(gap, s.speed)
        };
        let cooldown = if u.raw["weaponReady"] == false {
            h.reload.max(0) / 2
        } else {
            0
        };
        Some((travel.max(cooldown) as u32).min(OPENING_FRAMES))
    })
    .min()
    .unwrap_or(0)
}

impl Force {
    /// `weight` is the certainty in percent, `n` the number of equal units.
    pub fn add(&mut self, code: &str, s: Stats, hp: i32, weight: i32, n: i32) {
        self.add_timed(code, s, hp, weight, n, 0);
    }

    pub fn local<'a>(
        &mut self,
        u: Object,
        s: Stats,
        foes: impl Iterator<Item = (Cell, &'a Stats)>,
    ) {
        let delay = opening(u, &s, foes);
        self.add_timed(u.code, s, u.hp.unwrap_or(100), 100, 1, delay);
    }

    fn add_timed(&mut self, code: &str, s: Stats, hp: i32, weight: i32, n: i32, lost: u32) {
        if !fights(&s) || n <= 0 {
            return;
        }
        if !self.ranks.contains_key(code) {
            self.ranks.insert(code.to_owned(), (s, Rank::default()));
        }
        if let Some((_, r)) = self.ranks.get_mut(code) {
            r.n += n;
            r.weight += weight.clamp(0, 100) * n;
            r.hp += hp.clamp(1, 100) * n;
            r.lost_frames += lost * n as u32;
        }
    }
    /// Adds the guns and manned bunkers around the yard.
    pub fn garrison(&mut self, t: &crate::combat::Turn, attackers: Option<&[Target]>) {
        let measured = attackers.filter(|_| t.policy.knobs.on("post-cover"));
        for b in t.w.bases.iter().filter(|b| b.pos.d(t.w.home) <= 24 * 24) {
            if let Some(mut s) = crate::shelters::armed(t, *b) {
                if let Some(group) = measured
                    && !group.iter().any(|e| {
                        let h = s.hit(&e.stats);
                        let d =
                            ballistics::structure_center_distance(e.center(), b.pos, s.footprint);
                        h.damage > 0 && h.range > 0 && (h.min..=h.range).contains(&d)
                    })
                {
                    continue;
                }
                s.body_known = true;
                self.add(b.code, s, b.hp.unwrap_or(100), 100, 1);
            }
        }
    }
    pub fn len(&self) -> i32 {
        self.ranks.values().map(|x| x.1.n).sum()
    }
    fn entries(&self, first: u16) -> (Vec<ForceEntry>, i64) {
        let mut value = 0;
        let list = self
            .ranks
            .values()
            .enumerate()
            .map(|(i, (s, r))| {
                value += i64::from(s.price.max(0)) * i64::from(r.weight) / 100;
                ForceEntry {
                    profile: s.lanchester_profile(first + i as u16),
                    count_hundredths: r.weight,
                    arrival_frame: 0,
                    opening_delay: r.lost_frames / r.n.max(1) as u32,
                    hp_pct: (r.hp / r.n.max(1)).clamp(1, 100),
                }
            })
            .collect();
        (list, value)
    }
    /// The odds of a victory in basis points and the surviving share of the
    /// own value in percent.
    pub fn against(&self, foe: &Self) -> (u32, i64) {
        let (own, value) = self.entries(1);
        let (foe, _) = foe.entries(200);
        let p = evaluate(&own, &foe, &EngagementContext::default());
        (p.win_prob_bps, p.own_remaining_value * 100 / value.max(1))
    }

    pub fn guards_ground(&self) -> bool {
        self.ranks
            .values()
            .any(|(s, _)| s.lanchester_profile(0).can_hit_ground)
    }

    /// Expected output after the guards fall. Each rank keeps its own
    /// fraction of firepower, even when escorts take all the losses.
    pub fn assault(&self, foe: &Self, output: impl Fn(&Stats) -> i64) -> (u32, i64, i64) {
        let (own, value) = self.entries(1);
        let (foe, _) = foe.entries(200);
        let mut left = vec![0; own.len()];
        let p = evaluate_with_survival(&own, &foe, &EngagementContext::default(), &mut left);
        let damage = self
            .ranks
            .values()
            .zip(left)
            .map(|((s, r), bps)| output(s) * i64::from(r.n) * bps / 10_000)
            .sum();
        (
            p.win_prob_bps,
            p.own_remaining_value * 100 / value.max(1),
            damage,
        )
    }
}
