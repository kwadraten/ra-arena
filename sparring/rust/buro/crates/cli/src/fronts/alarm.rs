//! Calls the army home. Patrols, blockades and gathering columns keep their
//! missions while a handful of tanks takes the yard apart, because the usual
//! response asks for a few of the nearest units only. Once a body of enemies
//! has the base within reach, the Lanchester model weighs it against
//! everybody who arrives in time. If that is a victory, or if the plant is
//! under fire already, all of them go, and they go at the same targets.
use super::*;
use crate::operations::{RushDefense, balance::Force};
use std::collections::BTreeSet;

/// Evidence from the current observation only. If the roster cannot
/// assign every defender priced here, it keeps the usual full request.
pub(super) struct Cover<'a> {
    pub frame: u32,
    pub site: Cell,
    pub defenders: BTreeSet<Actor>,
    pub raiders: BTreeSet<&'a str>,
}

pub(super) enum Home<'a> {
    Mobilize(RushDefense),
    Covered(Cover<'a>),
}

impl Home<'_> {
    pub(super) fn defense(&self) -> Option<RushDefense> {
        match self {
            Self::Mobilize(d) => Some(*d),
            Self::Covered(_) => None,
        }
    }
}

/// Frames within which a unit has to reach the raiders to be of use.
pub(super) const ARRIVAL: i32 = 560;
/// Cells beyond the weapon range at which a raider counts.
const WARNING: i32 = 3;
/// The same while the alarm rings, so that it does not flicker.
const PURSUIT: i32 = 7;
/// Raiders within this distance of each other fight as one body.
pub(super) const BODY: i32 = 14;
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
    /// Escalate one concentrated threat. Only the roster owns responders.
    pub(super) fn alarm<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        members: &[Member],
    ) -> Option<Home<'a>> {
        if !t.policy.knobs.on("home-call") {
            return None;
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
        let ((lead, site), first) = head?;
        // Two bodies at two places are a matter for two squads, not for one
        // crowd that leaves either place open.
        if t.intel.targets.iter().any(|e| {
            ground(e) && e.center().d(first) > BODY * BODY && gap(e).is_some_and(|g| g.0 <= WARNING)
        }) {
            return None;
        }
        let raiders = t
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
            return None;
        }
        let near_site = |m: &Member| m.u.pos.d(site) <= BODY * BODY;
        let odds = |near: bool| {
            let mut own = Force::default();
            for m in crew.iter().filter(|m| !near || near_site(m)) {
                own.add(m.u.code, m.s, m.u.hp.unwrap_or(100), 100, 1);
            }
            let mobile = own.len();
            own.garrison(t, Some(&raiders));
            (own.against(&foe).0, own.len() > mobile)
        };
        let (local, armed) = odds(true);
        let worst =
            t.w.bases
                .iter()
                .filter(|b| plant.contains(&b.pos) && b.pos.d(first) <= BODY * BODY)
                .filter_map(|b| b.hp)
                .min()
                .unwrap_or(100);
        if trusted(local, worst, ringing) {
            // The existing battle estimate already includes the firing post.
            // Pass its exact local roster on, never a second strength bonus.
            if armed
                && t.policy.knobs.on("post-cover")
                && value >= NUISANCE
                && foe.len() as usize == raiders.len()
                && raiders.iter().all(|&e| !response::vulnerable(e))
            {
                let defenders = crew
                    .iter()
                    .filter(|m| near_site(m))
                    .map(|m| m.id)
                    .collect::<BTreeSet<_>>();
                if !defenders.is_empty() && defenders.iter().all(|&id| !self.retreat.returning(id))
                {
                    return Some(Home::Covered(Cover {
                        frame: t.w.frame,
                        site,
                        defenders,
                        raiders: raiders.iter().map(|e| e.object.id).collect(),
                    }));
                }
            }
            return None;
        }
        let call = verdict(value, odds(false).0, local, lead <= 1);
        if call == Call::None {
            return None;
        }
        self.rung = Some(t.w.frame);
        let gather = call == Call::Gather;
        a.events.push(if gather {
            "home_call_gathers"
        } else {
            "home_call_strikes"
        });
        let post = Cell(
            site.0 + 3 * (first.0 - site.0).signum(),
            site.1 + 3 * (first.1 - site.1).signum(),
        );
        Some(Home::Mobilize(RushDefense {
            anchor: defensive_post(t, post, first, 3),
            focus: (!gather).then_some(first),
            toward: first,
        }))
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
