//! An early infantry wave. The opening money becomes one crowd of basic
//! soldiers that walks as a body and hits the rival before armor or static
//! defenses exist. The square law decides at the departure and in every
//! contact whether to go on. A wave that would lose turns around and leaves
//! the game to the normal economy, so the plan is tried once.
use super::{mass::power, *};

/// Earliest and latest departure.
const EARLY: u32 = 2_400;
pub(super) const LATE: u32 = 7_000;
/// Members farther than this from the body do not count as part of it.
const LOOSE: i32 = 8;
/// Soldiers beyond this distance march on their own, as reinforcements.
const APART: i32 = 24;
/// Smaller groups wait at home instead of trickling in.
const GROUP: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Wave {
    #[default]
    Gather,
    March,
    Over,
}

/// Whether the crowd leaves. An unsettled seat is not worth a blind walk.
fn departs(n: usize, wanted: usize, frame: u32, settled: bool, own: i64, foe: i64) -> bool {
    settled && (EARLY..=LATE).contains(&frame) && n >= wanted && own * 2 >= foe * 3
}

/// A third less strength loses more than half of the exchange.
fn breaks(own: i64, foe: i64) -> bool {
    own * 3 < foe * 2
}

/// Every soldier counts for itself. One promoted man in front does not make
/// a crowd of veterans.
fn crowd(powers: impl Iterator<Item = i64>) -> (usize, i64) {
    powers.fold((0, 0), |(n, sum), p| (n + 1, sum + p))
}

fn basic(m: &Member) -> bool {
    crate::knowledge::BASIC_INFANTRY_CODES.contains(&m.u.code)
}

/// Compare only nearby production sites. The whole roster can be visible on
/// small maps. A third party still counts if it can fire into this approach.
fn neighbour(
    t: &Turn,
    heart: Cell,
    previous: Option<Cell>,
    soldier: &crate::rules::Stats,
) -> Option<(Cell, i64)> {
    let candidates = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && e.stats.building
                && matches!(
                    t.book.kind(e.object.code),
                    Kind::ConYard | Kind::Barracks | Kind::Factory | Kind::Refinery
                )
                && e.center().d(heart) <= APART * APART
                && t.intel.directive.operation.connected(heart, e.center())
                && !t.intel.knowledge.avoid(heart, e.center())
        })
        .take(48);
    let one = power(*soldier, 100, soldier).max(1);
    let guards = t
        .intel
        .knowledge
        .contacts
        .iter()
        .take(512)
        .filter_map(|c| {
            if c.cell.d(heart) > (APART + LOOSE * 2).pow(2) {
                return None;
            }
            let mut s = t.book.get(&c.code, &c.category, 0, None);
            if s.naval {
                return None;
            }
            if t.policy.knobs.on("hostile-bunkers") {
                s = crate::strategic::garrisoned(t.book, s);
            }
            let cost = power(s, c.health, soldier).min(one * 12);
            let range =
                (s.primary.range.max(s.secondary.range) / SCALE + 3).clamp(LOOSE, LOOSE * 2);
            (cost > 0).then_some((c.cell, range * range, cost))
        })
        .collect::<Vec<_>>();
    candidates
        .map(|e| {
            let site = e.center();
            let mid = Cell((site.0 + heart.0) / 2, (site.1 + heart.1) / 2);
            let foe = guards
                .iter()
                .filter(|(p, r, _)| p.d(site).min(p.d(mid)).min(p.d(heart)) <= *r)
                .map(|(_, _, v)| v)
                .sum::<i64>();
            let walk = site.d(heart).isqrt();
            let key = (
                Some(site) != previous,
                foe / one + i64::from(walk),
                walk,
                site,
            );
            (key, site, foe)
        })
        .min()
        .map(|(_, site, foe)| (site, foe))
}

fn formation(t: &Turn, body: &[Member]) -> (Cell, Stats, usize, i64) {
    let mut order = body.iter().map(|m| m.u.pos).collect::<Vec<_>>();
    // The median is a member's place even if the crowd is stretched.
    order.sort_unstable_by_key(|p| (p.0 + p.1, p.0));
    let heart = order[order.len() / 2];
    let soldier = t.book.get(body[0].u.code, "infantry", 0, None);
    // Distant soldiers may follow later. They cannot fund a departure
    // or win the contact for the group that is here now.
    let (count, own) = crowd(
        body.iter()
            .filter(|m| m.u.pos.d(heart) <= LOOSE * LOOSE)
            .map(|m| power(m.s, m.u.hp.unwrap_or(100), &soldier)),
    );
    (heart, soldier, count, own)
}

struct Contact {
    positions: Vec<Cell>,
    strength: i64,
}

impl Contact {
    fn read(t: &Turn, heart: Cell, sample: &Stats) -> Self {
        Self::around(&t.intel.targets, heart, sample, |_| true)
    }

    fn around<'a>(
        targets: &[Target<'a>],
        heart: Cell,
        sample: &Stats,
        mut eligible: impl FnMut(&Target<'a>) -> bool,
    ) -> Self {
        let mut positions = Vec::new();
        let mut strength = 0;
        for e in targets
            .iter()
            .filter(|e| {
                e.enemy
                    && e.danger > 0
                    && !e.stats.air
                    && !e.stats.naval
                    && e.center().d(heart) <= 12 * 12
                    && eligible(e)
            })
            .take(96)
        {
            positions.push(e.center());
            strength += power(e.stats, e.object.hp.unwrap_or(100), sample);
        }
        Self {
            positions,
            strength,
        }
    }

    fn repels(&self, count: usize, own: i64) -> bool {
        count >= 4 && self.positions.len() > 2 && breaks(own, self.strength)
    }
}

/// A distant look may end the opening once. Give the entire funded
/// column the best healthy shot in its ranks, including deployment.
/// At close quarters only the regular contact and firing rules apply.
pub(crate) fn probe_screened(
    targets: &[Target],
    seat: Cell,
    own: &[(Object, Stats)],
    planned: usize,
    guarding: impl Fn(&Target) -> bool,
) -> bool {
    let party = own
        .iter()
        .filter(|(u, _)| knowledge::BASIC_INFANTRY_CODES.contains(&u.code));
    let Some(&(_, sample)) = party.clone().next() else {
        return false;
    };
    for (u, s) in party.clone() {
        if !s.body_known
            || s.armor != sample.armor
            || u.pos.d(seat) <= APART * APART
            || u.raw["targetInRange"] == true
        {
            return false;
        }
    }
    // The opponent's armor need not match the attackers'. Price each
    // incoming gun against our common armor, and give the entire planned
    // wave its best possible shot at any of the visible defenders. This
    // deliberately favors the attack before a one-way cancellation.
    let mut seen = std::collections::BTreeSet::new();
    let mut best = 0;
    let contact = Contact::around(targets, seat, &sample, |e| {
        if e.object.category != "infantry"
            || !e.stats.body_known
            || e.object.hp.is_none_or(|hp| hp <= 0)
            || !guarding(e)
        {
            return false;
        }
        if seen.insert((e.object.code, e.stats.armor)) {
            for &(_, mut s) in party.clone() {
                best = best.max(power(s, 100, &e.stats));
                if s.deployed.base > 0 {
                    s.primary = s.deployed;
                    best = best.max(power(s, 100, &e.stats));
                }
            }
        }
        true
    });
    best > 0 && contact.repels(planned, best * planned as i64)
}

/// The duel probe borrows the same contact test before claiming the
/// soldiers. Don't let a home skirmish or a lone scout end the opening.
pub(crate) fn probe_repulsed(t: &Turn, a: &Activity, men: &[(Actor, Object)], seat: Cell) -> bool {
    if men.len() < 4 || t.intel.targets.len() < 3 {
        return false;
    }
    let body = men
        .iter()
        .map(|&(id, u)| Member {
            id,
            u,
            s: a.unit_profile(t, id, u),
        })
        .collect::<Vec<_>>();
    let (heart, _, count, own) = formation(t, &body);
    own > 0
        && heart.d(seat) < heart.d(t.w.home)
        && Contact::read(t, heart, &body[0].s).repels(count, own)
}

impl Commander {
    /// Takes the soldiers out of `members` while a wave is under way.
    pub(super) fn wave(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        if !t.policy.knobs.on("first-wave") || self.wave == Wave::Over {
            return;
        }
        let body = members
            .iter()
            .filter(|m| basic(m) && a.free_for_front(m.id))
            .copied()
            .collect::<Vec<_>>();
        let cleared = t.intel.directive.wave_closed
            || self.stats.objective.is_some_and(|goal| {
                self.cleared(t, goal, a.rear_alarm.is_some() || self.stats.threats > 0)
            });
        if t.w.frame > LATE && self.wave == Wave::Gather || body.is_empty() || cleared {
            if self.wave == Wave::March || t.w.frame > LATE || cleared {
                self.wave = Wave::Over;
                a.events.push("first_wave_over");
            }
            return;
        }
        let (heart, soldier, count, own) = formation(t, &body);
        let Some(plan) = a.wave_goal(t) else { return };
        let local = plan.local;
        // Once the nearby opponent is out, hand the surviving column to
        // the campaign planner. A duel may have a completely different front.
        if !local && self.wave == Wave::March && self.neighbour.is_some() {
            self.wave = Wave::Over;
            a.events.push("first_wave_over");
            return;
        }
        let (seat, local_foe) = if local {
            let locked = if self.wave == Wave::March {
                self.neighbour
            } else {
                None
            };
            let Some((p, foe)) = neighbour(t, heart, locked, &soldier) else {
                if self.wave == Wave::March {
                    self.wave = Wave::Over;
                    a.events.push("first_wave_over");
                }
                return;
            };
            (p, Some(foe))
        } else {
            let seat = t
                .intel
                .knowledge
                .primary()
                .and_then(|p| p.capital)
                .or(t.map.atlas.opposite);
            let Some(p) = seat else { return };
            (p, None)
        };
        if self.wave == Wave::Gather {
            // Remembered soldiers, vehicles and guns, valued like the crowd.
            let one = power(soldier, 100, &soldier).max(1);
            let foe = local_foe.unwrap_or_else(|| {
                t.intel
                    .knowledge
                    .contacts
                    .iter()
                    .map(|c| {
                        let mut s = t.book.get(&c.code, &c.category, 0, None);
                        if t.policy.knobs.on("hostile-bunkers") {
                            s = crate::strategic::garrisoned(t.book, s);
                        }
                        power(s, 100, &soldier).min(one * 12)
                    })
                    .sum::<i64>()
            });
            if local && self.neighbour != Some(seat) {
                self.dread = 0;
            }
            // A crowd that is out of sight for a moment has not gone away.
            self.neighbour = local.then_some(seat);
            self.dread = self.dread.max(foe);
            let Some(foe) = crate::economy::wave_opposition(
                t,
                soldier.speed,
                heart.d(seat).isqrt(),
                one,
                self.dread,
            ) else {
                return;
            };
            self.stats.wave = Some((count, own, foe));
            if !departs(
                count,
                plan.launch,
                t.w.frame,
                local || !t.map.atlas.unsettled,
                own,
                foe,
            ) {
                return;
            }
        }
        if local {
            if self.neighbour != Some(seat)
                && (t.w.frame > LATE || own * 2 < local_foe.unwrap_or_default() * 3)
            {
                self.wave = Wave::Over;
                a.events.push("first_wave_over");
                return;
            }
            self.neighbour = Some(seat);
        }
        // A rival crowd of the same kind is on its way. In the open it is an
        // even fight, at home the guns take part.
        if crate::campaign::rushing(t)
            && (!local || t.intel.directive.local_pressure > 0)
            && heart.d(t.w.home) < heart.d(seat)
        {
            self.wave = Wave::Over;
            a.events.push("first_wave_returns");
            return;
        }
        let clash = Contact::read(t, heart, &body[0].s);
        self.stats.wave = Some((count, own, clash.strength));
        if clash.repels(body.len(), own) {
            self.wave = Wave::Over;
            a.events.push("first_wave_breaks_off");
            return;
        }
        if self.wave == Wave::Gather {
            self.wave = Wave::March;
            a.events.push("first_wave_departs");
        }
        let contact = clash
            .positions
            .iter()
            .copied()
            .filter(|p| p.d(heart) <= 10 * 10)
            .min_by_key(|&p| (p.d(heart), p));
        // Structures are found from memory as well, the closest one first.
        let site = if local {
            Some(seat)
        } else {
            t.intel
                .knowledge
                .contacts
                .iter()
                .filter(|c| c.fixed && c.cell.d(seat) <= 30 * 30)
                .map(|c| {
                    (
                        c.cell.d(heart)
                            - if matches!(t.book.kind(&c.code), Kind::Barracks) {
                                64
                            } else {
                                0
                            },
                        c.cell,
                    )
                })
                .min()
                .map(|x| x.1)
        };
        let goal = contact.or(site).unwrap_or(seat);

        let (body, late): (Vec<_>, Vec<_>) = body
            .into_iter()
            .partition(|m| m.u.pos.d(heart) <= APART * APART);
        let loose = body
            .iter()
            .filter(|m| m.u.pos.d(heart) > LOOSE * LOOSE)
            .count();
        // Close to the first gun or building the body turns into a storm. The
        // front rank has waited for the others until here.
        let reached = contact.is_some() || site.is_some_and(|p| p.d(heart) <= 11 * 11);
        let storm = t.policy.knobs.on("storm")
            && reached
            && (loose * 4 <= body.len() || !clash.positions.is_empty());
        if storm {
            self.assault(a, &body, goal);
        }
        Detachment::Wave.advance(
            a,
            &body,
            goal,
            heart,
            !storm && contact.is_none() && loose * 5 > body.len(),
        );
        let home = t.w.home;
        let fresh = late.iter().filter(|m| m.u.pos.d(home) <= 15 * 15).count();
        let mut kept = Vec::new();
        for (i, m) in late.iter().enumerate() {
            if fresh < GROUP && m.u.pos.d(home) <= 15 * 15 {
                kept.push(m.id);
                continue;
            }
            a.assignments.insert(m.id, Detachment::Wave.order(heart, i));
        }
        members.retain(|m| !basic(m) || kept.contains(&m.id));
        a.events.push("first_wave");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wave_needs_a_known_seat_a_full_crowd_and_fair_odds() {
        assert!(departs(38, 37, 3_000, true, 38, 10));
        assert!(!departs(38, 37, 3_000, false, 38, 10), "seat unknown");
        assert!(!departs(30, 37, 3_000, true, 30, 10), "too few");
        assert!(
            !departs(38, 37, 3_000, true, 38, 26),
            "met by a strong guard"
        );
        assert!(!departs(38, 37, LATE + 1, true, 38, 0), "too late");
        assert!(!departs(8, 12, 3_000, true, 8, 0), "a handful is no wave");
    }

    #[test]
    fn one_veteran_does_not_promote_the_crowd() {
        // Twenty-seven soldiers met an equal guard, and the first had a kill.
        let green = std::iter::repeat_n(244, 26);
        let (n, all) = crowd(green.chain([402]));
        assert_eq!((n, all), (27, 6_746));
        assert!(!departs(n, 27, 2_600, true, all, 6_530));
        assert!(departs(27, 27, 2_600, true, 27 * 402, 6_530), "miscounted");
        // A crowd of real veterans still goes, and so does one without a guard.
        let (n, veterans) = crowd([402; 27].into_iter());
        assert!(departs(n, 27, 2_600, true, veterans, 6_530));
        assert!(departs(27, 27, 2_600, true, all, 0));
    }

    #[test]
    fn a_losing_contact_is_broken_off() {
        assert!(breaks(19, 30));
        assert!(!breaks(20, 30));
        assert!(!breaks(10, 0));
    }
}
