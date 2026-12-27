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
    watch: Option<Watch>,
}

/// Separate from the favorable-odds timer. A stationary pack can pin a
/// campaign indefinitely even when neither side can force a decisive win.
#[derive(Clone, Copy, Debug)]
struct Watch {
    post: Cell,
    anchor: Cell,
    since: u32,
    last: u32,
}

impl Watch {
    fn observe(previous: Option<Self>, now: u32, post: Cell, enemy: Cell) -> Self {
        if let Some(old) = previous
            && old.post == post
            && old.anchor.d(enemy) <= 4
            && now >= old.last
            && now - old.last <= 64
        {
            return Self { last: now, ..old };
        }
        Self {
            post,
            anchor: enemy,
            since: now,
            last: now,
        }
    }

    fn release(self, advancing: usize, pack: usize, chance: impl FnOnce() -> u32) -> bool {
        self.last - self.since >= 2 * PATIENCE && advancing >= pack && chance() >= CHARGE - 1_500
    }
}

fn quiet_assault(
    d: &crate::campaign::Directive,
    a: &Activity,
    clusters: &[(Reverse<usize>, Cell, &str)],
    radius: i32,
) -> bool {
    d.operation.assault
        && !d.operation.pause
        && !d.operation.recall
        && d.operation.rush_defense.is_none()
        && d.local_pressure == 0
        && a.rear_alarm.is_none()
        && !a.assignments.values().any(|o| o.role == Role::Intercept)
        && clusters.first().is_some_and(|&(_, p, owner)| {
            clusters
                .iter()
                .all(|&(_, q, other)| owner == other && p.d(q) <= 4 * radius * radius)
        })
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
                watch: self.watch,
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
    for m in line {
        own.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
    }
    for e in t.intel.targets.iter().filter(|e| {
        e.enemy && !e.stats.building && e.danger > 0 && e.center().d(enemy) <= BATTLE * BATTLE
    }) {
        foe.add(e.object.code, e.stats, e.object.hp.unwrap_or(100), 100, 1);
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

pub(super) fn assign(t: &Turn, members: &[Member], a: &mut Activity, standoff: &mut Standoff) {
    let k = t.policy.knobs;
    // Any missing observation, fresh alarm or second front breaks the wait.
    let previous = standoff.watch.take();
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
            clusters.push((Reverse(count), center, text(e.object.raw, "owner")));
        }
    }
    clusters.sort_unstable();
    let watch = k.on("line-release")
        && k.on("line-assault")
        && quiet_assault(&t.intel.directive, a, &clusters, radius);
    let mut handled = Vec::<Cell>::new();
    for (Reverse(pack), enemy, _) in clusters {
        if handled.len() >= 4 {
            break;
        }
        if handled.iter().any(|p| p.d(enemy) <= 4 * radius * radius) {
            continue;
        }
        handled.push(enemy);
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
                        || matches!(o.role, Role::Withdraw | Role::Scout | Role::Raid)
                        || o.role == Role::Intercept
                            && o.focus
                                .is_some_and(|p| p.d(enemy) > 144 && p.d(m.u.pos) < 100)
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
        let advancing = |m: &Member| {
            a.assignments
                .get(&m.id)
                .is_some_and(|o| o.role == Role::Advance)
        };
        let mut release = false;
        if watch
            && let Some(p) = post
            && line.iter().any(advancing)
            // A yard or factory can anchor a line, but contributes no fire.
            // Check the actual hostile reach even for a distant siege unit.
            && !t.intel.targets.iter().any(|e| {
                e.enemy
                    && (e.danger > 0 || response::vulnerable(*e))
                    && e.center().d(p).min(e.center().d(t.w.home))
                        <= BATTLE.max(crate::valuation::range(e.stats, false) + 2).pow(2)
            })
        {
            let held = Watch::observe(previous, t.w.frame, p, enemy);
            standoff.watch = Some(held);
            let column = line.iter().copied().filter(advancing).collect::<Vec<_>>();
            release = held.release(column.len(), pack, || odds(t, &column, enemy));
        }
        if release {
            // Restore only the original assault. Keep the post's defenders
            // and screens on the line and never manufacture new orders.
            line.retain(|m| !advancing(m));
            a.events.push("armor_line_release");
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
        let mut braced = false;
        for (i, m) in line.iter().chain(screens).enumerate() {
            braced = true;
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
        if braced {
            a.events.push("armor_line");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stationary_pack_releases_only_a_viable_column_after_a_long_wait() {
        let p = Cell(16, 16);
        let e = Cell(36, 16);
        let mut w = Watch::observe(None, 0, p, e);
        for now in (16..2 * PATIENCE).step_by(16) {
            w = Watch::observe(Some(w), now, p, e);
            assert!(!w.release(6, 4, || 5_000));
        }
        w = Watch::observe(Some(w), 2 * PATIENCE, p, Cell(35, 16));
        assert!(w.release(4, 4, || 4_500));
        assert!(!w.release(3, 4, || 5_900));
        assert!(!w.release(6, 4, || 4_499));
        for (now, post, pack) in [
            (w.last + 16, p, Cell(33, 16)),
            (w.last + 16, Cell(17, 16), e),
            (w.last + 80, p, e),
        ] {
            assert!(!Watch::observe(Some(w), now, post, pack).release(6, 4, || 5_000));
        }
    }

    #[test]
    fn separate_contacts_and_emergencies_veto_release() {
        let mut d = crate::campaign::Directive::default();
        let mut a = Activity::default();
        let pack = (Reverse(4), Cell(24, 16), "one");
        assert!(!quiet_assault(&d, &a, &[pack], 4));
        d.operation.assault = true;
        assert!(quiet_assault(&d, &a, &[pack], 4));
        for other in [
            (Reverse(4), Cell(24, 25), "one"),
            (Reverse(5), Cell(24, 16), "two"),
        ] {
            assert!(!quiet_assault(&d, &a, &[pack, other], 4));
        }
        a.rear_alarm = Some(Cell(12, 17));
        assert!(!quiet_assault(&d, &a, &[pack], 4));
        a.rear_alarm = None;
        d.local_pressure = 1;
        assert!(!quiet_assault(&d, &a, &[pack], 4));
        d.local_pressure = 0;
        d.operation.recall = true;
        assert!(!quiet_assault(&d, &a, &[pack], 4));
        d.operation.recall = false;
        assert!(quiet_assault(&d, &a, &[pack], 4));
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
