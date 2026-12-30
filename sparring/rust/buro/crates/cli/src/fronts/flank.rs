//! A mobile force can leave only if the garrison holds and the survivors
//! of the second battle can damage a known building in time. Prefer a
//! small fast detachment and the lane furthest from the rival's field army.
use super::{mass::power, *};
use crate::{
    navigation::corridors::{Lane, Network, Perimeter},
    operations::{
        Seat,
        balance::{Force, fights},
        is_ours, rivals,
    },
};

/// Frames between two looks at the balance.
const REFRESH: u32 = 128;
/// After a strike the force is rebuilt first.
const PAUSE: u32 = 2_400;
/// Budget for fire on one building before relief, in frames.
const WINDOW: i64 = 450;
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
    team: BTreeMap<Actor, Seat>,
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
    pub(super) fn cancel(&mut self, a: &mut Activity) {
        if self.strike.take().is_some() {
            a.events.push("second_line_released");
        }
    }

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

/// Probe fast suffixes, retaining only a verified split. The final home
/// check matters for mixed arms where adding a unit can change matchups.
fn split(
    n: usize,
    defends: impl Fn(usize) -> bool,
    attacks: impl Fn(usize) -> (u32, i64),
) -> Option<(usize, u32, i64)> {
    // Small forces can be checked exhaustively. On larger fronts use
    // binary probes, then try neighbours if the matchups were not monotone.
    const PROBES: usize = 12;
    let verify = |size| {
        let keep = n - size;
        let (odds, left) = attacks(size);
        (wins(odds, left) && defends(keep)).then_some((keep, odds, left))
    };
    if n <= PROBES {
        return (1..=n).find_map(verify);
    }
    let reserve = fewest(n, &defends).unwrap_or(0);
    let limit = n - reserve;
    let candidate = fewest(limit, &|size| {
        if size == 0 {
            return false;
        }
        let (odds, left) = attacks(size);
        wins(odds, left)
    });
    if let Some(size) = candidate {
        if let Some(result) = verify(size) {
            return Some(result);
        }
        return (1..=PROBES / 2)
            .flat_map(|d| [size.saturating_sub(d), size + d])
            .filter(|&k| k > 0 && k <= n)
            .find_map(verify);
    }
    // Even the largest available team lost. Sample smaller mixed forces.
    let samples = PROBES.min(limit.saturating_sub(1));
    (1..=samples)
        .map(|i| i * limit / (samples + 1))
        .find_map(verify)
}

/// Match the four-frame inter-shot delay used by the combat model.
fn demolition(h: buro_search::Hit) -> i64 {
    if h.reload <= 0 || h.damage <= 0 || h.suicide {
        return 0;
    }
    let burst = i64::from(h.burst.max(1));
    let cycle = i64::from(h.reload) + 4 * (burst - 1);
    let tail = (WINDOW % cycle + 3) / 4;
    (WINDOW / cycle * burst + tail.min(burst)) * i64::from(h.damage)
}

fn target(t: &Turn, seat: Cell) -> Option<(Cell, Stats, i64)> {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed && c.cell.d(seat) <= YARD * YARD)
        .filter_map(|c| {
            let site = t.book.get(&c.code, &c.category, 0, None);
            if !site.body_known || !site.building || site.full <= 0 {
                return None;
            }
            let health = (i64::from(site.full) * i64::from(c.health.clamp(1, 100)) + 99) / 100;
            let priority = match t.book.kind(&c.code) {
                Kind::ConYard => 0,
                Kind::Factory | Kind::Barracks => 1,
                Kind::Refinery => 2,
                _ => 3,
            };
            Some(((priority, c.cell.d(seat), c.cell), (c.cell, site, health)))
        })
        .min_by_key(|x| x.0)
        .map(|x| x.1)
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

fn eligible(t: &Turn, a: &Activity, m: &Member, continuing: bool) -> bool {
    a.free_for_front(m.id)
        && fights(&m.s)
        && !m.s.primary.suicide
        && !eruption::deterred(t, m.u.code)
        && (continuing || m.u.hp.unwrap_or(100) >= 45)
        && is_ours(t, m.u)
}

impl Commander {
    /// Takes the soldiers of the second line out of `members`.
    pub(super) fn flank(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        let now = t.w.frame;
        let limit = t.intel.directive.raid_limit();
        if limit == 0
            || !t.policy.knobs.on("two-lines")
            || now <= wave::LATE
            || self.wave == wave::Wave::March
            || self.rung.is_some_and(|f| now.saturating_sub(f) <= 160)
        {
            self.second.cancel(a);
            return;
        }
        let rival = t.intel.knowledge.primary();
        let settled = t.map.atlas.opposite.filter(|_| !t.map.atlas.unsettled);
        let Some(seat) = rival.and_then(|p| p.capital).or(settled) else {
            self.second.cancel(a);
            return;
        };
        self.second
            .network
            .refresh(t.map, t.w.home, seat, now, Perimeter::observe(t, seat));
        if let Some(strike) = &self.second.strike {
            if strike.seat != seat || strike.team.len() > limit {
                self.second.cancel(a);
                return;
            }
            self.strike(t, a, members, seat);
            return;
        }
        if now < self.second.rest || self.second.looked.is_some_and(|f| now - f < REFRESH) {
            return;
        }
        self.second.looked = Some(now);
        let mut body = members
            .iter()
            .filter(|m| eligible(t, a, m, false) && m.u.pos.d(t.w.home) <= 30 * 30)
            .copied()
            .collect::<Vec<_>>();
        if body.is_empty() {
            return;
        }
        let far = |p: Cell| p.d(seat) > YARD * YARD;
        // A vacant yard gives perfect battle odds even to a lone scout.
        // Require enough effective fire to exploit the opening.
        let Some((_, site, health)) = target(t, seat) else {
            return;
        };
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
        let army = rivals(t, true, &|c| !c.fixed && far(c.cell));
        // Unseen soldiers may be anywhere, so they count on both sides.
        let guard = rivals(t, true, &|c| !far(c.cell));
        // Slow soldiers next to the guns stay, fast vehicles go.
        body.sort_by_key(|m| (m.s.speed * 20 + m.u.pos.d(t.w.home).isqrt(), m.id));
        let add = |mut f: Force, list: &[Member]| {
            for m in list {
                f.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
            }
            f
        };
        let mut posts = Force::default();
        posts.garrison(t, None);
        let defends = |k| {
            let home = add(posts.clone(), &body[..k]);
            home.guards_ground() && (army.len() == 0 || holds(home.against(&army).0))
        };
        let attacks = |size| {
            if size > limit {
                return (0, 0);
            }
            let team = &body[body.len() - size..];
            let (odds, left, damage) =
                add(Force::default(), team).assault(&guard, |s| demolition(s.hit(&site)));
            if damage >= health {
                (odds, left)
            } else {
                (0, 0)
            }
        };
        let Some((hold, odds, left)) = split(
            body.len(),
            |n| n >= body.len().saturating_sub(limit) && defends(n),
            attacks,
        ) else {
            return;
        };
        let team = &body[hold..];
        self.stats.second = Some((hold, team.len(), odds, left));
        let way = self.second.network.lanes[i].cells.clone();
        self.second.strike = Some(Strike {
            team: team.iter().map(|m| (m.id, Seat::new(m.u))).collect(),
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
        // Rebuild the column from this decision's available pool. A new
        // actor inherits the destination and phase, never the old order.
        let available = members
            .iter()
            .map(|m| (m.id, m))
            .collect::<BTreeMap<_, _>>();
        let active = Seat::resolve(t, &s.team, 8, |old, id, _| {
            available
                .get(&id)
                .is_some_and(|m| eligible(t, a, m, old == id))
        });
        let body = active.iter().map(|id| *available[id]).collect::<Vec<_>>();
        let over = |me: &mut Self, a: &mut Activity, why: &'static str| {
            me.second.rest = now.saturating_add(PAUSE);
            a.events.push(why);
        };
        if body.is_empty() {
            over(self, a, "second_line_spent");
            return;
        }
        let Some((goal_site, site, _)) = target(t, seat) else {
            over(self, a, "second_line_target_lost");
            return;
        };
        if !body.iter().any(|m| demolition(m.s.hit(&site)) > 0) {
            over(self, a, "second_line_spent");
            return;
        }
        if body.iter().any(|m| !s.team.contains_key(&m.id)) {
            a.events.push("second_line_reformed");
        }
        s.team = body.iter().map(|m| (m.id, Seat::new(m.u))).collect();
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
        if own * 3 < foe * 2 {
            over(self, a, "second_line_breaks_off");
            return;
        }
        if let Phase::Gather(since) = s.phase {
            let post = s.way[8.min(s.way.len() - 1)];
            let there = body.iter().filter(|m| m.u.pos.d(post) <= 7 * 7).count();
            if there * 5 >= body.len() * 4 || now - since > 640 {
                s.phase = Phase::March;
            }
            for (i, m) in body.iter().enumerate() {
                a.assignments.insert(m.id, Detachment::Flank.order(post, i));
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
                contact.unwrap_or(goal_site)
            } else {
                let i = nearest(&s.way, heart);
                contact.unwrap_or(s.way[(i + 13).min(s.way.len() - 1)])
            };

            let loose = body
                .iter()
                .filter(|m| m.u.pos.d(heart) > LOOSE * LOOSE)
                .count();
            if t.policy.knobs.on("storm") && (s.phase == Phase::Assault || contact.is_some()) {
                self.assault(a, &body, goal);
            }
            Detachment::Flank.advance(
                a,
                &body,
                goal,
                heart,
                contact.is_none() && loose * 4 > body.len(),
            );
        }
        members.retain(|m| !active.contains(&m.id));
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

    #[test]
    fn allocation_tracks_both_fronts() {
        for (name, n, home, raid, want) in [
            ("single", 3, 1, 1, Some(2)),
            ("small", 8, 3, 5, Some(3)),
            ("large", 34, 10, 19, Some(15)),
            ("unsafe", 8, 4, 5, None),
            ("all needed", 8, 8, 1, None),
            ("empty", 0, 0, 0, None),
            ("reinforced", 9, 4, 5, Some(4)),
        ] {
            let result = split(
                n,
                |k| k >= home,
                |k| if k >= raid { (8500, 70) } else { (7900, 40) },
            );
            assert_eq!(
                result.map(|r| r.0),
                want,
                "{name}: n={n} home={home} raid={raid}"
            );
        }
    }

    #[test]
    fn a_full_roster_still_has_a_bounded_search() {
        let calls = std::cell::Cell::new(0);
        let none = split(
            384,
            |n| n >= 32,
            |_| {
                calls.set(calls.get() + 1);
                (0, 0)
            },
        );
        assert!(none.is_none());
        assert!(calls.get() <= 13);
    }

    #[test]
    fn mixed_ranks_recheck_the_actual_defenders() {
        for n in [8, 32] {
            assert_eq!(
                split(n, |k| k != n - 1, |_| (9000, 80)),
                Some((n - 2, 9000, 80))
            );
            assert_eq!(
                split(
                    n,
                    |k| k != n - 1,
                    |k| if k == 1 { (9000, 80) } else { (0, 0) }
                ),
                None
            );
        }
    }

    #[test]
    fn burst_shots_pay_for_the_gap_and_missing_weapons_do_no_damage() {
        let mut h = buro_search::Hit {
            damage: 1,
            burst: 2,
            reload: 4,
            ..Default::default()
        };
        assert_eq!(demolition(h), 113);
        h.reload = 40;
        h.burst = 1;
        assert_eq!(demolition(h), 12);
        h.reload = 0;
        assert_eq!(demolition(h), 0);
        assert_eq!(demolition(Default::default()), 0);
    }
}

#[cfg(test)]
mod continuity {
    use super::*;
    use crate::{
        fronts::tests::{base, unit, with_map},
        memory::Memory,
        rules::tests::compile,
        strategic::Intel,
        tracking::Registry,
    };

    #[test]
    fn the_flank_keeps_its_column_without_claiming_other_soldiers() {
        // One gun delivers 144 damage in the window. The 1100 HP yard
        // requires eight guns, including the faster tracked transport.
        let book = compile(
            "[BuildingTypes]\n4=NACNST\n[NACNST]\nArmor=none\nStrength=1100\nCost=3000\nConstructionYard=yes\n[InfantryTypes]\n4=E2\n[E2]\nArmor=none\nSpeed=4\nCost=100\nStrength=100\nPrimary=Gun\n[VehicleTypes]\n5=HTK\n[HTK]\nArmor=heavy\nSpeed=8\nCost=500\nStrength=180\nPrimary=Gun",
        );
        let mut commander = Commander::default();
        let mut registry = Registry::default();
        // Force the group fallback even when motion tracking is enabled by default.
        registry.disable_motion = true;
        let mut previous = Vec::new();
        for (frame, n, ready) in [
            (7008, 7, 8),
            (7024, 7, 8),
            (7040, 7, 8),
            (7056, 5, 5),
            (7072, 0, 1),
            (7088, 0, 0),
        ] {
            let mut v = base();
            v["frame"] = json!(frame);
            v["tick"] = json!(frame / 16);
            v["enemies"] = json!([{"id":"hq","type":"NACNST","owner":"P2","category":"building","x":91,"y":19,"health":100}]);
            let x = 14 + (frame - 7008) / 16;
            let mut us = (0..14).map(|i| unit(i, "E2", 5, 19)).collect::<Vec<_>>();
            us.extend((14..14 + n).map(|i| unit(i, "E2", x, 19)));
            us.push(unit(21, "HTK", x, 20));
            if frame >= 7056 {
                us.push(unit(22, "APOC", x, 19));
            }
            if frame == 7088 {
                us.push(unit(23, "HTK", x + 2, 20));
            }
            for (j, u) in us.iter_mut().enumerate() {
                u["id"] = json!(format!("u{frame}_{j}"));
            }
            v["units"] = json!(us);
            with_map(&v, &[], |t| {
                let ids = registry.advance(t.w, &book);
                let mut intel = Intel::read(t.w, &book, t.policy);
                Memory::default().observe(t.w, t.map, &book, &mut intel, t.policy);
                // This identity/formation test explicitly funds the eight-member flank.
                intel.directive.raids = 8;
                let observed = Turn {
                    ids: &ids,
                    intel: &intel,
                    book: &book,
                    ..*t
                };
                let mut a = Activity::default();
                let mut members = ids
                    .units
                    .iter()
                    .map(|(&id, &u)| Member {
                        id,
                        u,
                        s: book.profile(u),
                    })
                    .collect::<Vec<_>>();
                if frame == 7056 || frame == 7088 {
                    let busy = ids.id(t.w.units[14]);
                    a.occupied.insert(busy);
                    members.retain(|m| m.id != busy);
                }
                if frame == 7056 {
                    a.assignments.insert(
                        ids.id(t.w.units[15]),
                        Assignment::new(Role::Cover, t.w.home, 0, 0),
                    );
                }
                commander.flank(&observed, &mut a, &mut members);
                assert_eq!(a.assignments.len(), ready, "{frame}: {:?}", a.events);
                if frame == 7056 {
                    assert_eq!(a.assignments[&ids.id(t.w.units[15])].role, Role::Cover);
                }
                if frame == 7088 {
                    assert!(a.events.contains(&"second_line_spent"));
                    assert!(commander.second.strike.is_none());
                }
                assert_eq!(
                    a.events.contains(&"second_line_reformed"),
                    (7024..=7056).contains(&frame)
                );
                assert_eq!(a.events.contains(&"second_line_departs"), frame == 7008);
                assert!(
                    a.assignments.keys().all(|&id| {
                        let u = ids.get(id).unwrap();
                        matches!(u.code, "E2" | "HTK") && u.pos.0 == x && !a.occupied.contains(&id)
                    }),
                    "{frame}"
                );
                assert!(
                    previous.iter().all(|id| !ids.units.contains_key(id)),
                    "the fixture must lose the old IDs on {frame}"
                );
                previous = a
                    .assignments
                    .keys()
                    .filter(|id| ids.units[id].code == "E2")
                    .copied()
                    .collect();
                assert!(members.iter().all(|m| {
                    a.assignments
                        .get(&m.id)
                        .is_none_or(|job| job.role != Role::Advance)
                }));
            });
        }
    }
}
