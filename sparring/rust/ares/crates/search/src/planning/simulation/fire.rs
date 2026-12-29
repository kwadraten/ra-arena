//! A teammate's effective direct damage can cover at most its own value
//! across the two enemy reload windows. Fire is local to a rollout prefix.
use super::*;

#[derive(Clone, Copy)]
struct Strike {
    from: usize,
    to: usize,
    at: i32,
    value: i64,
}
#[derive(Clone)]
pub(super) struct Cover {
    received: Vec<Strike>,
    replies: Vec<Strike>,
    lost: [i32; MAX_ACTORS],
}
impl Default for Cover {
    fn default() -> Self {
        Self {
            received: vec![],
            replies: vec![],
            lost: [i32::MAX; MAX_ACTORS],
        }
    }
}
impl Cover {
    pub(super) fn lost(&mut self, i: usize, at: i32) {
        self.lost[i] = self.lost[i].min(at);
    }

    pub(super) fn cost(&self, e: &Evidence) -> i64 {
        if self.received.is_empty() {
            return 0;
        }
        let mut start = [i32::MAX; MAX_ACTORS];
        for x in &self.received {
            start[x.from] = start[x.from].min(x.at);
        }
        let mut gaps = Vec::with_capacity(self.received.len());
        for x in &self.received {
            let r = e.b.hit(x.from, x.to).reload.max(1);
            let age = x.at - start[x.from];
            if age < 2 * r {
                gaps.push((x, r, if age < r { 8 } else { 16 }, x.value));
            }
        }
        for y in &self.replies {
            let weight = |x: &Strike, r: i32| {
                if x.from != y.to || e.squads[x.to] & bit(y.from) == 0 || y.at > self.lost[x.to] {
                    0
                } else {
                    i64::from((r - (x.at - y.at).abs()).max(0)) * 10000 / i64::from(r)
                }
            };
            let sum = gaps.iter().map(|&(x, r, _, _)| weight(x, r)).sum::<i64>();
            if sum == 0 {
                continue;
            }
            for (x, r, _, gap) in &mut gaps {
                *gap -= y.value * weight(x, *r) / sum.max(10000);
            }
        }
        gaps.into_iter()
            .map(|(_, _, den, gap)| gap.max(0) / den)
            .sum()
    }
}
impl Sim {
    pub(super) fn direct_hit(
        &mut self,
        e: &Evidence,
        i: usize,
        j: usize,
        at: i32,
        damage: i32,
        prior: i32,
    ) {
        if !e.c.fire_cycles || e.supporting == 0 || self.same(i, j) {
            return;
        }
        let incoming = i >= e.b.friendly;
        if self.side(i) != usize::from(incoming)
            || e.supporting & bit(if incoming { j } else { i }) == 0
        {
            return;
        }
        let hp = self.pieces[j].hp - prior;
        if hp <= 0 {
            return;
        }
        let a = e.b.actors[j];
        let x = Strike {
            from: i,
            to: j,
            at,
            value: i64::from(hp.min(damage)) * i64::from(a.value) * 100 / i64::from(a.full),
        };
        if incoming {
            self.fire.received.push(x);
            if hp <= damage {
                self.fire.lost(j, at);
            }
        } else {
            self.fire.replies.push(x);
        }
    }

    pub(super) fn unsupported(&self, e: &Evidence) -> i64 {
        let mut cost = 0;
        for i in 0..e.b.menus.len() {
            if e.supporting & bit(i) == 0 || !self.active(e, i) || self.side(i) != 0 {
                continue;
            }
            let can_hit = |a: usize, b: usize| {
                let h = e.b.hit(a, b);
                h.damage > 0
                    && self.active(e, a)
                    && !self.same(a, b)
                    && (h.min..=h.range).contains(&self.pieces[a].at.distance(self.pieces[b].at))
            };
            for j in e.b.friendly..e.n {
                if can_hit(j, i)
                    && !(0..e.b.menus.len())
                        .any(|k| e.squads[i] & e.supporting & bit(k) != 0 && can_hit(k, j))
                {
                    let a = e.b.actors[i];
                    cost += i64::from(a.value)
                        * 100
                        * i64::from(e.b.hit(j, i).damage.min(self.pieces[i].hp))
                        / i64::from(a.full)
                        / 8;
                }
            }
        }
        cost
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planning::{
        Context, Orders,
        tests::{battle, weapon},
    };

    #[test]
    fn direct_return_requires_a_living_squadmate_and_effective_damage() {
        let mut b = battle(2, 1);
        weapon(&mut b, 2, 0, 16).reload = 64;
        weapon(&mut b, 1, 2, 16);
        for (group, from, at, prior, expected) in [
            (1, 1, 0, 0, 0),
            (1, 1, 32, 0, 500),
            (1, 1, 64, 0, 1000),
            (1, 1, 0, 92, 500),
            (1, 0, 0, 0, 1000),
            (2, 1, 0, 0, 0),
        ] {
            let c = Context {
                squads: vec![1, group, 0],
                orders: vec![
                    Orders {
                        mutual_fire: true,
                        ..Default::default()
                    };
                    2
                ],
                ..Default::default()
            };
            let e = Evidence::new(&b, &c).unwrap();
            let mut sim = Sim::new(&e, Reply::Nearest);
            sim.direct_hit(&e, 2, 0, 0, 16, 0);
            sim.direct_hit(&e, from, 2, at, 16, prior);
            sim.finish(&e);
            assert_eq!(
                sim.events.unsupported, expected,
                "{group} {from} {at} {prior}"
            );
        }
    }
    #[test]
    fn one_return_cannot_cover_two_attacks_or_rescue_a_casualty() {
        let mut b = battle(2, 1);
        weapon(&mut b, 2, 0, 16).reload = 32;
        let c = Context {
            squads: vec![1, 1, 0],
            orders: vec![
                Orders {
                    mutual_fire: true,
                    ..Default::default()
                };
                2
            ],
            ..Default::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut sim = Sim::new(&e, Reply::Nearest);
        for t in [0, 0, 32, 64] {
            sim.direct_hit(&e, 2, 0, t, 16, 0);
        }
        sim.direct_hit(&e, 1, 2, 0, 16, 0);
        sim.finish(&e);
        assert_eq!(sim.events.unsupported, 1500);
        sim.fire.lost(0, 20);
        sim.direct_hit(&e, 1, 2, 32, 16, 0);
        sim.finish(&e);
        assert_eq!(sim.events.unsupported, 1500);
    }
}
