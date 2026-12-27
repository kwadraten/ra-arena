//! Calls the army home. Patrols, blockades and gathering columns keep their
//! missions while a handful of tanks takes the yard apart, because the usual
//! response asks for a few of the nearest units only. Once a body of enemies
//! has the base within reach, the Lanchester model weighs it against
//! everybody who arrives in time. If that is a victory, or if the plant is
//! under fire already, all of them go, and they go at the same targets.
use super::*;
use crate::operations::balance::Force;

/// Frames within which a unit has to reach the raiders to be of use.
const ARRIVAL: i32 = 560;
/// Cells beyond the weapon range at which a raider counts.
const WARNING: i32 = 3;
/// The same while the alarm rings, so that it does not flicker.
const PURSUIT: i32 = 7;
/// Raiders within this distance of each other fight as one body.
const BODY: i32 = 14;
/// Credits of raiders that the usual response deals with, about three tanks.
const NUISANCE: i32 = 2_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    /// The usual rules apply.
    None,
    /// Everybody meets at the threatened building.
    Gather,
    Strike,
}

/// `all` and `local` are odds in basis points with everybody in reach and with
/// those who already stand there. `fire` means that the plant is being hit.
fn verdict(value: i32, all: u32, local: u32, fire: bool) -> Call {
    if value < NUISANCE {
        Call::None
    } else if fire && all >= 1_000 {
        // Without the plant the units that stayed out are worth nothing.
        Call::Strike
    } else if all < 4_000 {
        Call::None
    } else if fire || local >= 5_500 {
        Call::Strike
    } else {
        Call::Gather
    }
}

/// Whether the squad on the spot settles the matter. Once a structure has
/// lost a quarter of its strength, it evidently does not.
fn trusted(local: u32, worst: i32, ringing: bool) -> bool {
    !ringing && local >= 8_000 && worst >= 75
}

fn reach(s: &Stats) -> i32 {
    s.primary.range.max(s.secondary.range) / SCALE
}

fn ground(e: &Target) -> bool {
    e.enemy
        && !e.stats.building
        && !e.stats.air
        && !e.stats.naval
        && !e.miner
        && e.danger > 0
        && !building(e.object)
}

impl Commander {
    /// Takes everybody who answers the alarm out of `members`.
    pub(super) fn alarm(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        if !t.policy.knobs.on("home-call") {
            return;
        }
        let ringing = self
            .rung
            .is_some_and(|f| t.w.frame.saturating_sub(f) <= 160);
        let extra = if ringing { PURSUIT } else { WARNING };
        let plant =
            t.w.bases
                .iter()
                .filter(|b| {
                    matches!(
                        t.book.kind(b.code),
                        Kind::ConYard
                            | Kind::Factory
                            | Kind::Barracks
                            | Kind::Refinery
                            | Kind::Power
                            | Kind::Radar
                            | Kind::Lab
                            | Kind::Repair
                    )
                })
                .map(|b| b.pos)
                .collect::<Vec<_>>();
        let gap = |e: &Target| {
            plant
                .iter()
                .map(|p| (p.d(e.center()).isqrt() - reach(&e.stats), *p))
                .min()
        };
        let head = t
            .intel
            .targets
            .iter()
            .filter(|e| ground(e))
            .filter_map(|e| gap(e).filter(|g| g.0 <= extra).map(|g| (g, e.center())))
            .min();
        let Some(((lead, site), first)) = head else {
            return;
        };
        // Two bodies at two places are a matter for two squads, not for one
        // crowd that leaves either place open.
        if t.intel.targets.iter().any(|e| {
            ground(e) && e.center().d(first) > BODY * BODY && gap(e).is_some_and(|g| g.0 <= WARNING)
        }) {
            return;
        }
        let mut raiders = t
            .intel
            .targets
            .iter()
            .filter(|e| ground(e) && e.center().d(first) <= BODY * BODY)
            .take(64)
            .copied()
            .collect::<Vec<_>>();
        let mut foe = Force::default();
        for e in &raiders {
            foe.add(e.object.code, e.stats, e.object.hp.unwrap_or(100), 100, 1);
        }
        let value = raiders.iter().map(|e| e.stats.price.max(0)).sum::<i32>();
        let able = |m: &&Member| {
            let way = point(m.u.pos).distance(point(first));
            m.s.speed > 0
                && (way / m.s.speed.max(1)) <= ARRIVAL
                && !eruption::deterred(t, m.u.code)
                && raiders.iter().any(|e| m.s.hit(&e.stats).damage > 0)
        };
        let crew = members.iter().filter(able).copied().collect::<Vec<_>>();
        if crew.is_empty() {
            return;
        }
        let odds = |near: bool| {
            let mut own = Force::default();
            for m in crew
                .iter()
                .filter(|m| !near || m.u.pos.d(site) <= BODY * BODY)
            {
                own.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
            }
            own.garrison(t);
            own.against(&foe).0
        };
        let local = odds(true);
        let worst =
            t.w.bases
                .iter()
                .filter(|b| plant.contains(&b.pos) && b.pos.d(first) <= BODY * BODY)
                .filter_map(|b| b.hp)
                .min()
                .unwrap_or(100);
        let call = verdict(value, odds(false), local, lead <= 1);
        if call == Call::None || trusted(local, worst, ringing) {
            return;
        }
        self.rung = Some(t.w.frame);
        if call == Call::Gather {
            let post = Cell(
                site.0 + 3 * (first.0 - site.0).signum(),
                site.1 + 3 * (first.1 - site.1).signum(),
            );
            for (i, m) in crew.iter().enumerate() {
                a.assignments
                    .insert(m.id, Assignment::new(Role::Cover, post, i, 0));
            }
            a.events.push("home_call_gathers");
        } else {
            // Long guns on thin armor first, then whatever is worth most per
            // hit point.
            raiders.sort_by_key(|e| {
                let hp = e.stats.hp(e.object).max(1);
                let long = reach(&e.stats) >= 8;
                (
                    Reverse(e.stats.price.max(1) * 1_000 / hp * if long { 3 } else { 1 }),
                    e.center(),
                )
            });
            let total = value.max(1) as usize;
            let mut orders = BTreeMap::new();
            for e in &raiders {
                let part = crew.len() * e.stats.price.max(0) as usize;
                let n = part.div_ceil(total).max(1);
                send(
                    t,
                    &crew,
                    &mut orders,
                    Sortie::Intercept,
                    *e,
                    n,
                    &self.routes,
                );
            }
            for e in &raiders {
                send(
                    t,
                    &crew,
                    &mut orders,
                    Sortie::Intercept,
                    *e,
                    crew.len(),
                    &self.routes,
                );
            }
            a.assignments.extend(orders);
            a.events.push("home_call_strikes");
        }
        self.stats.threats = raiders.len();
        members.retain(|m| !a.assignments.contains_key(&m.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nuisance_or_a_lost_cause_leaves_the_missions_alone() {
        assert_eq!(verdict(500, 9_500, 9_500, true), Call::None);
        assert_eq!(verdict(NUISANCE - 1, 9_500, 9_500, true), Call::None);
        assert_eq!(verdict(4_000, 3_000, 500, false), Call::None);
        assert_eq!(verdict(4_000, 500, 500, true), Call::None);
    }

    #[test]
    fn a_strong_squad_is_left_alone_until_the_plant_suffers() {
        assert!(trusted(9_000, 90, false));
        assert!(!trusted(9_000, 60, false));
        assert!(!trusted(5_000, 100, false));
        assert!(
            !trusted(9_000, 90, true),
            "the alarm rings until they are gone"
        );
    }

    #[test]
    fn a_plant_under_fire_brings_everybody() {
        assert_eq!(verdict(4_000, 1_500, 500, true), Call::Strike);
        assert_eq!(verdict(4_000, 9_000, 500, true), Call::Strike);
    }

    #[test]
    fn a_body_forms_before_it_strikes() {
        assert_eq!(verdict(4_000, 9_000, 2_000, false), Call::Gather);
        assert_eq!(verdict(4_000, 9_000, 6_000, false), Call::Strike);
    }
}
