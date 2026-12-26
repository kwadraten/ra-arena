//! Two lines at once. Separate ways to the rival are worked out from the
//! known ground ahead of time. The home line keeps just the force that stops
//! the rival's field army beside the guns. When the rest beats whatever
//! guards his base, it leaves on the way farthest from that army. The rival
//! then loses his base or takes his army back, and either way he stops
//! pressing. The line at home has the first call on every soldier.
use super::{mass::power, *};
use crate::{
    navigation::corridors::{Lane, Network, Perimeter},
    operations::{
        balance::{Force, fights},
        rivals,
    },
};
use std::collections::BTreeSet;

/// The first wave has the soldiers until then.
const EARLY: u32 = 7_000;
/// Frames between two looks at the balance.
const REFRESH: u32 = 128;
/// After a strike the force is rebuilt first.
const PAUSE: u32 = 2_400;
/// Smaller groups are lost one by one.
const GROUP: usize = 14;
/// Whatever stands this close to the rival's seat guards it.
const YARD: i32 = 20;
/// Closer than this to his army, a way counts as blocked.
const CLEAR: i32 = 13;
const LOOSE: i32 = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Gather(u32),
    March,
    Assault,
}

struct Strike {
    team: BTreeSet<Actor>,
    way: Vec<Cell>,
    seat: Cell,
    phase: Phase,
}

#[derive(Default)]
pub(super) struct Flank {
    network: Network,
    strike: Option<Strike>,
    rest: u32,
    looked: Option<u32>,
}

impl Flank {
    pub(super) fn ways(&self) -> usize {
        self.network.lanes.len()
    }
}

/// The home line holds with a clear margin, since the guard of the base is
/// lost for good if the guess is wrong.
fn holds(odds: u32) -> bool {
    odds >= 7_000
}
/// The other line wins clearly and with half of its strength left.
fn wins(odds: u32, left: i64) -> bool {
    odds >= 8_000 && left >= 45
}

/// The smallest prefix that passes, if the predicate is monotone.
fn fewest(n: usize, ok: &dyn Fn(usize) -> bool) -> Option<usize> {
    if !ok(n) {
        return None;
    }
    let (mut low, mut high) = (0, n);
    while low < high {
        let mid = (low + high) / 2;
        if ok(mid) { high = mid } else { low = mid + 1 }
    }
    Some(high)
}

/// How far the way stays from the rival's field army. Its two ends are the
/// same for every way.
fn clearance(cells: &[Cell], army: &[Cell]) -> i32 {
    let end = (cells.len() / 6).min(10);
    let mid = &cells[end..cells.len() - end];
    army.iter()
        .flat_map(|a| mid.iter().step_by(3).map(move |p| p.d(*a)))
        .min()
        .map_or(99, |d| d.isqrt())
}

fn best(lanes: &[Lane], army: &[Cell]) -> Option<usize> {
    lanes
        .iter()
        .enumerate()
        .filter(|(_, l)| l.cells.len() > 12)
        .map(|(i, l)| (i, clearance(&l.cells, army).min(30), l.length))
        .filter(|x| x.1 >= CLEAR)
        // A longer way has to be clearly emptier.
        .max_by_key(|&(i, clear, length)| (clear * 40 - length as i32 / 10, Reverse(i)))
        .map(|x| x.0)
}

impl Commander {
    /// Takes the soldiers of the second line out of `members`.
    pub(super) fn flank(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        let now = t.w.frame;
        if !t.policy.knobs.on("two-lines") || now < EARLY || self.wave == wave::Wave::March {
            return;
        }
        let rival = t.intel.knowledge.primary();
        let settled = t.map.atlas.opposite.filter(|_| !t.map.atlas.unsettled);
        let Some(seat) = rival.and_then(|p| p.capital).or(settled) else {
            return;
        };
        self.second
            .network
            .refresh(t.map, t.w.home, seat, now, Perimeter::observe(t, seat));
        if self.second.strike.is_some() {
            self.strike(t, a, members, seat);
            return;
        }
        if now < self.second.rest || self.second.looked.is_some_and(|f| now - f < REFRESH) {
            return;
        }
        self.second.looked = Some(now);
        let mut body = members
            .iter()
            .filter(|m| {
                fights(&m.s)
                    && !m.s.primary.suicide
                    && !eruption::deterred(t, m.u.code)
                    && m.u.hp.unwrap_or(100) >= 45
                    && m.u.pos.d(t.w.home) <= 30 * 30
            })
            .copied()
            .collect::<Vec<_>>();
        if body.len() < GROUP {
            return;
        }
        let far = |p: Cell| p.d(seat) > YARD * YARD;
        let army = rivals(t, true, &|c| !c.fixed && far(c.cell));
        // Unseen soldiers may be anywhere, so they count on both sides.
        let guard = rivals(t, true, &|c| !far(c.cell));
        // Slow soldiers next to the guns stay, fast vehicles go.
        body.sort_by_key(|m| (m.s.speed * 20 + m.u.pos.d(t.w.home).isqrt(), m.id));
        let force = |list: &[Member]| {
            let mut f = Force::default();
            for m in list {
                f.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
            }
            f
        };
        let hold = fewest(body.len(), &|k| {
            let mut home = force(&body[..k]);
            home.garrison(t);
            home.len() > 0 && holds(home.against(&army).0) || army.len() == 0
        });
        let Some(hold) = hold else { return };
        // A few always stay against single raiders.
        let team = &body[hold.max(4).min(body.len())..];
        if team.len() < GROUP {
            return;
        }
        let (odds, left) = force(team).against(&guard);
        self.stats.second = Some((hold, team.len(), odds, left));
        if !wins(odds, left) {
            return;
        }
        let field = t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| !c.fixed && c.category != "aircraft" && far(c.cell))
            .filter(|c| now.saturating_sub(c.seen) <= 900)
            .map(|c| c.cell)
            .collect::<Vec<_>>();
        let Some(i) = best(&self.second.network.lanes, &field) else {
            return;
        };
        let way = self.second.network.lanes[i].cells.clone();
        self.second.strike = Some(Strike {
            team: team.iter().map(|m| m.id).collect(),
            way,
            seat,
            phase: Phase::Gather(now),
        });
        a.events.push("second_line_departs");
        self.strike(t, a, members, seat);
    }

    fn strike(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>, seat: Cell) {
        let now = t.w.frame;
        let Some(mut s) = self.second.strike.take() else {
            return;
        };
        // Soldiers in a duel belong to the combat controller for a moment and
        // are missing among the members. They are still part of the strike.
        let body = s
            .team
            .iter()
            .filter_map(|&id| {
                let &u = t.ids.units.get(&id)?;
                let s = t.book.profile(u);
                Some(Member { id, u, s })
            })
            .collect::<Vec<_>>();
        let over = |me: &mut Self, a: &mut Activity, why: &'static str| {
            me.second.rest = now + PAUSE;
            a.events.push(why);
        };
        if body.len() < 5 {
            over(self, a, "second_line_spent");
            return;
        }
        let free = body
            .iter()
            .filter(|m| members.iter().any(|x| x.id == m.id))
            .copied()
            .collect::<Vec<_>>();
        let mut order = body.iter().map(|m| m.u.pos).collect::<Vec<_>>();
        order.sort_unstable_by_key(|p| (p.d(s.seat), *p));
        let heart = order[order.len() / 2];
        let sample = body[0].s;
        let near = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.danger > 0
                    && !e.stats.air
                    && !e.stats.naval
                    && e.center().d(heart) <= 11 * 11
            })
            .take(96)
            .collect::<Vec<_>>();
        let foe = near
            .iter()
            .map(|e| power(e.stats, e.object.hp.unwrap_or(100), &sample))
            .sum::<i64>();
        let own = body
            .iter()
            .filter(|m| m.u.pos.d(heart) <= 9 * 9)
            .map(|m| {
                let model = near.first().map_or(&sample, |e| &e.stats);
                power(m.s, m.u.hp.unwrap_or(100), model)
            })
            .sum::<i64>();
        if near.len() > 2 && own * 3 < foe * 2 {
            over(self, a, "second_line_breaks_off");
            return;
        }
        if let Phase::Gather(since) = s.phase {
            let post = s.way[8.min(s.way.len() - 1)];
            let there = body.iter().filter(|m| m.u.pos.d(post) <= 7 * 7).count();
            if there * 5 >= body.len() * 4 || now - since > 640 {
                s.phase = Phase::March;
            }
            for (i, m) in free.iter().enumerate() {
                a.assignments
                    .insert(m.id, Assignment::new(Role::Advance, post, i, 0));
            }
        } else {
            if heart.d(seat) <= 18 * 18 && s.phase == Phase::March {
                s.phase = Phase::Assault;
                a.events.push("second_line_arrives");
            }
            let contact = near
                .iter()
                .min_by_key(|e| (e.center().d(heart), e.center()))
                .map(|e| e.center());
            let goal = if s.phase == Phase::Assault {
                let site = t
                    .intel
                    .knowledge
                    .contacts
                    .iter()
                    .filter(|c| c.fixed && c.cell.d(seat) <= 30 * 30)
                    .map(|c| {
                        let prize = match t.book.kind(&c.code) {
                            Kind::ConYard => 160,
                            Kind::Barracks | Kind::Factory => 120,
                            Kind::Refinery => 60,
                            _ => 0,
                        };
                        (c.cell.d(heart) - prize, c.cell)
                    })
                    .min()
                    .map(|x| x.1);
                contact.or(site).unwrap_or(seat)
            } else {
                let i = nearest(&s.way, heart);
                contact.unwrap_or(s.way[(i + 13).min(s.way.len() - 1)])
            };
            let far = heart.d(goal).isqrt();
            let loose = body
                .iter()
                .filter(|m| m.u.pos.d(heart) > LOOSE * LOOSE)
                .count();
            if t.policy.knobs.on("storm") && (s.phase == Phase::Assault || contact.is_some()) {
                self.assault(a, &free, goal);
            }
            for (i, m) in free.iter().enumerate() {
                let mut o = Assignment::new(Role::Advance, goal, i, 0);
                o.focus = Some(goal);
                let lead = far - m.u.pos.d(goal).isqrt();
                // Fast vehicles wait for the slow half of the body.
                if contact.is_none() && loose * 4 > body.len() && lead > 3 {
                    o.station = Some(m.u.pos);
                }
                a.assignments.insert(m.id, o);
            }
        }
        members.retain(|m| !s.team.contains(&m.id));
        a.events.push("second_line");
        self.second.strike = Some(s);
    }
}

fn nearest(way: &[Cell], p: Cell) -> usize {
    (0..way.len()).min_by_key(|&i| way[i].d(p)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(cells: Vec<Cell>, length: u32) -> Lane {
        Lane {
            entry: None,
            cells,
            length,
            bridges: 0,
        }
    }

    #[test]
    fn the_second_line_avoids_the_army_and_does_not_wander() {
        let near = lane((0..60).map(|x| Cell(x, 20)).collect(), 600);
        let far = lane((0..60).map(|x| Cell(x, 50)).collect(), 760);
        let lanes = [near, far];
        // Nobody is in the field, so the short way is right.
        assert_eq!(best(&lanes, &[]), Some(0));
        assert_eq!(best(&lanes, &[Cell(30, 18)]), Some(1));
        // With an army between both of them there is no second line.
        assert_eq!(best(&lanes, &[Cell(30, 30), Cell(30, 42)]), None);
        assert_eq!(best(&[], &[]), None);
    }

    #[test]
    fn home_keeps_the_fewest_that_hold() {
        assert_eq!(fewest(40, &|k| k >= 17), Some(17));
        assert_eq!(fewest(40, &|_| true), Some(0));
        assert_eq!(fewest(40, &|_| false), None, "nobody can be spared");
        assert!(holds(7_000) && !holds(6_900));
        assert!(wins(8_000, 45) && !wins(8_000, 30) && !wins(7_000, 80));
    }
}
