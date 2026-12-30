//! Respond to a compact armored contact before it overruns a local post.
//! Only visible vehicles of one owner contribute. Never pool distant lanes.
use super::*;
use crate::operations::balance::Force;
use crate::params::P;
pub(super) const LINE: usize = expedition::ESCORT + 8;

/// Odds in basis points from which a line in the open field attacks.
const CHARGE: u32 = 6_000;
/// Cells around the pack in which others take part in the battle.
const BATTLE: i32 = 12;

/// How long a line with a post behind it waits for a charge.
const PATIENCE: u32 = 480;
/// A line that has not been formed for that long starts to wait anew.
const PAUSE: u32 = 640;

/// A line waits for a charge. A rival who stays at home never charges, and two
/// armies that watch each other until the clock runs out have both failed to
/// win. The better one of them has to move.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Standoff {
    since: u32,
    last: Option<u32>,
    gap: i32,
    open: bool,
}

impl Standoff {
    /// `gap` is the distance to the pack, `field` a line without a post.
    fn tired(&mut self, now: u32, gap: i32, field: bool, odds: u32) -> bool {
        let fresh = self.last.is_none_or(|f| now.saturating_sub(f) > PAUSE);
        // An open line closes only when the battle turns, not at every loss.
        let better = odds
            >= if self.open && !fresh {
                CHARGE - 1_500
            } else {
                CHARGE
            };
        if fresh || !better || !self.open && gap + 3 <= self.gap {
            *self = Self {
                since: now,
                last: Some(now),
                gap,
                open: false,
            };
        }
        self.last = Some(now);
        self.open |= better && (field || now.saturating_sub(self.since) >= PATIENCE);
        self.open
    }
}

/// The chance of the line against the pack and the known guns around it.
fn odds(t: &Turn, line: &[Member], enemy: Cell) -> u32 {
    let (mut own, mut foe) = (Force::default(), Force::default());
    let pack = t.intel.targets.iter().filter(|e| {
        e.enemy && !e.stats.building && e.danger > 0 && e.center().d(enemy) <= BATTLE * BATTLE
    });
    // Estimate travel only for a small, observed exchange. Use the ordinary
    // composition model for large groups, ambiguous enemies and static guns.
    let local = t.policy.knobs.on("opening-fire")
        && !t.w.multiple_rivals()
        && pack.clone().take(33).count() <= 32;
    for m in line {
        if local {
            own.local(m.u, m.s, pack.clone().map(|e| (e.center(), &e.stats)));
        } else {
            own.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
        }
    }
    for e in pack {
        if local {
            foe.local(e.object, e.stats, line.iter().map(|m| (m.u.pos, &m.s)));
        } else {
            foe.add(e.object.code, e.stats, e.object.hp.unwrap_or(100), 100, 1);
        }
    }
    for c in t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| c.fixed && c.quality >= 40 && c.cell.d(enemy) <= BATTLE * BATTLE)
    {
        let mut s = t.book.get(&c.code, &c.category, 0, None);
        s.body_known |= s.primary.base > 0;
        foe.add(&c.code, s, 100, c.quality.min(100), 1);
    }
    own.against(&foe).0
}

/// Cells around the house of the closed ranks in which nobody forms a line of
/// his own.
const FRONT: i32 = 26;

/// `front` is the house before which the ranks are closed. Three tanks and
/// three cars once formed a line at a refinery ten cells beside it. They met
/// eight heavy tanks alone and were gone after 500 frames, and the men with
/// missiles lay out of range.
pub(super) fn assign(
    t: &Turn,
    members: &[Member],
    a: &mut Activity,
    standoff: &mut Standoff,
    front: Option<Cell>,
) {
    let k = t.policy.knobs;
    let front = front.filter(|_| k.on("one-line"));
    if !k.on("armor-line") || !k.on("formation") || !k.on("micro") || a.race.is_some() {
        return;
    }
    let threshold = k.get(P::ArmorLinePackCount) as usize;
    let radius = k.get(P::ArmorLinePackRadius);
    let support = k.get(P::ArmorLineSupportRadius);
    let visible = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && crate::valuation::line(e.stats, e.object.category)
                && !e.stats.air
                && !e.stats.naval
                && e.stats.speed > 0
                && e.stats.primary.base > 0
        })
        .take(96)
        .collect::<Vec<_>>();
    if visible.len() < threshold {
        return;
    }
    let mut clusters = Vec::new();
    for e in &visible {
        let center = e.center();
        let count = visible
            .iter()
            .filter(|p| {
                text(p.object.raw, "owner") == text(e.object.raw, "owner")
                    && p.center().d(center) <= radius * radius
            })
            .count();
        if count >= threshold {
            clusters.push((Reverse(count), center));
        }
    }
    clusters.sort_unstable();
    let mut handled = Vec::<Cell>::new();
    for (_, enemy) in clusters {
        if handled.len() >= 4 {
            break;
        }
        if handled.iter().any(|p| p.d(enemy) <= 4 * radius * radius) {
            continue;
        }
        handled.push(enemy);
        if front.is_some_and(|p| p.d(enemy) <= FRONT * FRONT) {
            a.events.push("one_line");
            continue;
        }
        // Prefer cover that can contribute to this contact. A lone distant
        // turret cannot pull a field army away from its own engagement.
        let posts =
            t.w.bases
                .iter()
                .filter(|b| b.pos.d(enemy) <= (support + 10).pow(2))
                .take(96)
                .filter_map(|&b| {
                    let s = t.book.profile(b);
                    let gun = s.primary.ground
                        && s.primary.base > 0
                        && (!s.powered || t.w.surplus.is_some_and(|p| p >= 0));
                    let cover = gun || s.can_occupy && s.occupy_fire || s.bunker;
                    (cover
                        || matches!(
                            t.book.kind(b.code),
                            Kind::ConYard | Kind::Factory | Kind::Refinery
                        ))
                    .then_some((b.pos.d(enemy).isqrt() - if cover { 6 } else { 0 }, b.pos))
                });
        let post = posts.min().map(|(_, p)| p);
        let eligible = |m: &&Member| {
            !a.occupied.contains(&m.id)
                && !a.braced.contains(&m.id)
                && !a.riders.contains_key(&m.id)
                && !a.psychic.contains_key(&m.id)
                && !a.breaking.contains(&m.id)
                && m.u.hp.unwrap_or(100) > 35
                && !t.intel.directive.trade.force.contains(&m.id)
                && !a.assignments.get(&m.id).is_some_and(|o| {
                    o.escort()
                        || o.lane == expedition::CONTROL
                        || matches!(o.role, Role::Withdraw | Role::Scout | Role::Raid)
                        // A responder can join the line at its own incident.
                        // Only the dispatcher may release an assigned group
                        // to a different contact, including during the march.
                        || o.role == Role::Intercept && o.focus.is_some_and(|p| {
                            p.d(enemy) > BATTLE * BATTLE
                                && (o.group.is_some() || p.d(m.u.pos) < 100)
                        })
                })
        };
        let candidates = members.iter().filter(eligible).copied().collect::<Vec<_>>();
        let armor = candidates
            .iter()
            .copied()
            .filter(|m| {
                crate::valuation::line(m.s, m.u.category)
                    && m.s.primary.base > 0
                    && (m.u.pos.d(enemy) <= support * support
                        || post.is_some_and(|p| m.u.pos.d(p) <= support * support))
            })
            .collect::<Vec<_>>();
        if armor.len() < 2 {
            continue;
        }
        let middle = formation::center(&armor);
        let post = post.filter(|p| p.d(middle) <= support * support);
        let center = if let Some(p) = post {
            let d = p.d(enemy).isqrt().max(1);
            Cell(p.0 + 2 * (enemy.0 - p.0) / d, p.1 + 2 * (enemy.1 - p.1) / d)
        } else {
            // A distant enemy parked at its own base is not a charge.
            if middle.d(enemy) > 144 {
                continue;
            }
            middle
        };
        if !t.map.in_playfield(center) {
            continue;
        }
        let mut line = armor
            .into_iter()
            .filter(|m| m.u.pos.d(center) <= support * support)
            .collect::<Vec<_>>();
        if line.len() < 2 {
            continue;
        }
        line.sort_by_key(|m| (m.u.pos.d(center), m.id));
        line.truncate(18);
        if k.on("line-assault")
            && standoff.tired(
                t.w.frame,
                enemy.d(center).isqrt(),
                post.is_none(),
                odds(t, &line, enemy),
            )
        {
            a.events.push("armor_line_opens");
            continue;
        }
        let screens = candidates
            .iter()
            .filter(|m| {
                m.u.category == "infantry"
                    && combatant(t.book, m.u.code)
                    && m.s.primary.base > 0
                    && m.s.speed > 0
                    && m.u.pos.d(center) <= support.min(14).pow(2)
            })
            .take(6);
        for (i, m) in line.iter().chain(screens).enumerate() {
            let mut order = Assignment::new(Role::Cover, center, i, LINE);
            // Keep the emergency responders' role and group identity so the
            // coordinated exit planner can still pull out a losing column.
            if let Some(prior) = a.assignments.get(&m.id) {
                order.group = prior.group;
                if prior.role == Role::Intercept {
                    order.role = Role::Intercept;
                }
            }
            order.focus = Some(enemy);
            a.assignments.insert(m.id, order);
            a.braced.insert(m.id);
        }
        a.events.push("armor_line");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(ours: usize, theirs: usize, flags: &[&str]) -> u32 {
        use crate::fronts::tests::{base, unit, with_map};
        let mut v = base();
        v["units"] = json!(
            (0..10)
                .map(|i| unit(i, "APOC", if i < ours { 20 } else { 12 }, 17 + i as i32))
                .collect::<Vec<_>>()
        );
        v["enemies"]=json!((0..10).map(|i|json!({"type":"APOC","category":"vehicle","id":format!("e{i}"),"health":100,"owner":"P2","x":if i<theirs {25} else {33},"y":17+i})).collect::<Vec<_>>());
        let mut result = None;
        with_map(&v, flags, |t| {
            let members =
                t.w.units
                    .iter()
                    .map(|&u| Member {
                        id: t.ids.id(u),
                        u,
                        s: t.book.profile(u),
                    })
                    .collect::<Vec<_>>();
            result = Some(odds(t, &members, Cell(25, 21)));
        });
        result.unwrap()
    }

    #[test]
    fn the_same_ten_tanks_can_have_opposite_openings() {
        let ahead = exchange(8, 4, &[]);
        let behind = exchange(4, 8, &[]);
        assert!(ahead > 5000 && behind < 5000, "{ahead} {behind}");
        assert_eq!(ahead + behind, 10000);
        assert_eq!(exchange(8, 8, &[]), 5000);
        assert_eq!(exchange(4, 4, &[]), 5000);
        assert_eq!(exchange(8, 4, &["--ablate", "opening-fire"]), 5000);
    }

    #[test]
    fn the_better_army_ends_a_standoff_and_the_weaker_one_waits() {
        let mut s = Standoff::default();
        assert!(!s.tired(1_000, 17, false, 8_000));
        assert!(!s.tired(1_400, 17, false, 8_000));
        assert!(s.tired(1_480, 17, false, 8_000));
        assert!(
            s.tired(1_600, 9, false, 5_000),
            "a loss is no reason to stop"
        );
        assert!(!s.tired(1_700, 9, false, 3_000), "the battle has turned");
        assert!(!s.tired(1_716, 9, false, 9_000), "the wait starts again");
        let mut weak = Standoff::default();
        assert!(!(0..100).any(|i| weak.tired(1_000 + i * 16, 17, false, 5_500)));
    }

    #[test]
    fn a_charge_meets_the_line_and_the_open_field_needs_no_patience() {
        let mut s = Standoff::default();
        for i in 0..60 {
            let gap = 40 - i as i32;
            assert!(!s.tired(1_000 + i * 16, gap, false, 9_000), "they come");
        }
        assert!(Standoff::default().tired(1_000, 9, true, 9_000));
        let mut late = Standoff::default();
        late.tired(1_000, 17, false, 9_000);
        assert!(!late.tired(1_000 + PAUSE + PATIENCE, 17, false, 9_000));
    }
}
