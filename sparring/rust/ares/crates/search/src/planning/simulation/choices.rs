//! Directed proposals use the simulated state. They are still only proposals:
//! all remaining opponent hypotheses evaluate exactly the same continuation.
use super::*;
use crate::planning::menu::{Book, Codes, movement};

impl Sim {
    pub(in crate::planning) fn assign(
        &self,
        e: &Evidence,
        book: &Book,
        seed: Codes,
        now: i32,
        reverse: bool,
    ) -> Codes {
        let mut orders = seed;
        let mut reserved = [0; MAX_ACTORS];
        for unit in 0..book.rank.len() {
            let i = book.rank[if reverse {
                book.rank.len() - 1 - unit
            } else {
                unit
            }];
            if !self.active(e, i) || self.side(i) != 0 || self.hidden & bit(i) != 0 {
                continue;
            }
            let p = self.pieces[i];
            let mut best = None;
            let mut utility = i64::MIN;
            for &k in &book.choices[i] {
                let act = e.b.menus[i].legal[k as usize];
                let j = match act {
                    Act::Pursue(j) | Act::Cross(j, _) => j,
                    _ => continue,
                };
                if self.alive & !self.hidden & bit(j) == 0
                    || self.same(i, j)
                    || !self.available(e, i, j)
                {
                    continue;
                }
                let target = self.pieces[j];
                let t = e.b.actors[j];
                let h = self.hit(e, i, j);
                let ability = e.ability(i, j);
                if ability.is_some_and(|r| !self.valid_cast(i, j, r)) {
                    continue;
                }
                let d = p.at.distance(target.at);
                let gap = (d - e.reach(i, j, h)).max(0);
                if d < h.min
                    || gap > 0
                        && (e.controller(i) || !self.mobile(e, i) || e.blocked[i] & bit(j) != 0)
                {
                    continue;
                }
                let flight = if ability.is_none() && matches!(act, Act::Pursue(_)) {
                    e.flight(i, j, d.min(h.range))
                } else {
                    0
                };
                let frames = (gap / e.b.actors[i].speed.max(1)).max(p.ready - now) + flight;
                if frames >= 128 - now {
                    continue;
                }
                let pending = self.pending_loss(j, now + frames);
                let hp = (target.hp - reserved[j] - pending).max(0);
                let useful = if ability.is_some() || matches!(act, Act::Cross(..)) {
                    hp
                } else {
                    e.b.payload(i, j, h, d).min(hp)
                };
                if useful <= 0 {
                    continue;
                }
                let mut v =
                    i64::from(useful) * (i64::from(t.value) + i64::from(t.threat) + 100) * 64
                        / (i64::from(t.full) * i64::from(16 + frames));
                if useful >= hp {
                    v += i64::from(t.threat + t.value / 2);
                }
                if v > utility {
                    utility = v;
                    best = Some((k, j, useful));
                }
            }
            let vulnerable = self.occupied[i] > 0
                || p.ready >= now + STEP && (e.b.actors[i].hp * 2 < e.b.actors[i].full || now > 0);
            if let Some((k, j, damage)) = best
                && !vulnerable
            {
                orders[i] = k;
                reserved[j] += damage;
            } else if let Some(&k) = book.choices[i].iter().max_by_key(|&&k| movement(e, i, k))
                && movement(e, i, k) > i64::MIN
            {
                orders[i] = k;
            }
        }
        orders
    }
}
