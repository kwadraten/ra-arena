//! Forces on two sides, grouped by type, for the Lanchester model.
use crate::rules::Stats;
use ares_strategy::lanchester::{EngagementContext, ForceEntry, evaluate, evaluate_with_survival};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
struct Rank {
    n: i32,
    hp: i32,
    weight: i32,
}

#[derive(Clone, Default)]
pub(crate) struct Force {
    ranks: BTreeMap<String, (Stats, Rank)>,
}

/// Whether a type counts in a ground battle.
pub(crate) fn fights(s: &Stats) -> bool {
    s.body_known && !s.air && !s.naval && s.primary.base > 0
}

impl Force {
    /// `weight` is the certainty in percent, `n` the number of equal units.
    pub fn add(&mut self, code: &str, s: Stats, hp: i32, weight: i32, n: i32) {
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
        }
    }
    /// Adds the guns and manned bunkers around the yard.
    pub fn garrison(&mut self, t: &crate::combat::Turn) {
        for b in t.w.bases.iter().filter(|b| b.pos.d(t.w.home) <= 24 * 24) {
            if let Some(mut s) = crate::shelters::armed(t, *b) {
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
