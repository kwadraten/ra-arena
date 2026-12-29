//! An opening that looks before it insures itself. Ten riflemen and a pillbox
//! cost as much as two workers. Bought blindly, they left four tanks against
//! nine at frame 11,000. A dog reaches the rival's yard by frame 3,700, and a
//! crowd of soldiers needs three thousand frames more for the way.
use super::*;
use crate::{investment::Investment, knowledge::BASIC_INFANTRY_CODES, production::Production};

/// Enough to stop engineers, dogs and a few scouts.
const PICKET: usize = 5;
/// Without news from the dog the usual insurance is bought from then on.
const NEWS: u32 = 4_200;
/// By then the usual rules know the rival.
const UNTIL: u32 = 7_000;
/// Soldiers of a rival who does not come with a crowd.
const HANDFUL: usize = 8;
/// On a shorter way a crowd arrives before the answer to it.
const FAR: i32 = 60;
/// On this one no crowd arrives while the yard is on its way.
const LONG: i32 = 90;
/// Workers that come before the second tank.
const HANDS: usize = 4;
/// Workers in the end, and the frame until which one of them still pays before
/// the first column comes. A worker earns 500 credits in 900 frames. A tank
/// army whose drivers earned a third more met four workers in every lost game.
const MANY: usize = 6;
const LATE: u32 = 8_500;

#[derive(Clone, Copy, Debug, Default)]
struct Look {
    frame: u32,
    /// The rival's yard or a production building was seen.
    seen: bool,
    /// Cells to the rival.
    way: Option<i32>,
    crowd: usize,
    /// Fighting value close to home, other than single scouts.
    near: usize,
}

fn quiet(l: Look) -> bool {
    l.frame < if l.seen { UNTIL } else { NEWS }
        && l.way.is_some_and(|d| d >= FAR)
        && l.crowd < HANDFUL
        && l.near < 3
}

fn look(t: &Turn) -> Look {
    let foes = &t.intel.knowledge.enemies;
    let p = t.intel.knowledge.primary();
    Look {
        frame: t.w.frame,
        seen: p.is_some_and(|p| p.capital.is_some() || p.production_seen),
        way: p
            .and_then(|p| p.capital)
            .or(t.map.atlas.opposite)
            .map(|q| q.d(t.w.home).isqrt()),
        crowd: foes.values().map(|p| p.foot.max(p.crowd)).sum(),
        near: t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy && !e.stats.building && e.danger > 0 && e.center().d(t.w.home) <= 30 * 30
            })
            .count(),
    }
}

/// Whether nothing speaks for an early attack. Houses of the engine are known
/// to send one, and at sea other rules hold.
pub(crate) fn calm(t: &Turn) -> bool {
    t.policy.knobs.on("first-look") && usual(t) && quiet(look(t))
}

/// Whether the yard may leave with a single tank although no dog came through.
/// In four matches an enemy dog stopped the scout, and the yard waited 2,500
/// frames for a second tank. Three of them were lost. The four that left at
/// once were won.
pub(crate) fn remote(t: &Turn) -> bool {
    t.policy.knobs.on("lone-march") && usual(t) && unreachable(look(t))
}

fn unreachable(l: Look) -> bool {
    l.frame < UNTIL && l.way.is_some_and(|d| d >= LONG) && l.crowd < HANDFUL && l.near < 3
}

fn usual(t: &Turn) -> bool {
    !t.policy.maritime()
        && !t.w.multiple_rivals()
        && !engine::mechanical(t)
        && !crate::campaign::rushing(t)
        && !matches!(
            engine::response(t),
            engine::Reply::Hold { .. } | engine::Reply::AntiFoot | engine::Reply::AntiArmor
        )
}

/// Purchases that wait for the news.
pub(super) fn defers(t: &Turn, m: &Investment, code: &str) -> bool {
    let man = BASIC_INFANTRY_CODES.contains(&code);
    let gun = t.w.offers.iter().any(|a| {
        a["kind"] == "produce" && text(a, "type") == code && text(a, "category") == "defense"
    });
    if !man && !gun || !calm(t) || m.landing_gun() == Some(code) {
        return false;
    }
    gun || t.w.count(BASIC_INFANTRY_CODES) + crate::shelters::crew(t) >= PICKET
}

/// Workers before tanks as long as nobody comes. The first tank leaves with
/// the yard, so it only waits for the second worker.
fn hands(tanks: usize, docks: usize) -> usize {
    if tanks == 0 { 2 } else { HANDS.min(2 * docks) }
}

/// Whether tanks far away are no reason to stop at four workers.
fn prospers(l: Look) -> bool {
    l.frame < LATE && l.way.is_some_and(|d| d >= FAR) && l.crowd < HANDFUL && l.near < 3
}

/// The number of workers up to which another one comes before the army.
pub(super) fn staff(t: &Turn) -> usize {
    let more = t.policy.knobs.on("more-hands")
        && t.policy.knobs.on("early-miner")
        && !t.policy.maritime()
        && !t.w.multiple_rivals()
        && !engine::mechanical(t)
        && !crate::campaign::rushing(t)
        && t.w.count(TANK) > 0
        && count_kind(t.w, t.book, Kind::Refinery) >= 2
        && prospers(look(t));
    if more { MANY } else { HANDS }
}

pub(super) fn worker(t: &Turn, m: &Investment, p: &Production) -> bool {
    let docks = count_kind(t.w, t.book, Kind::Refinery);
    let staff = staff(t);
    let goal = if staff > HANDS {
        staff
    } else {
        hands(t.w.count(TANK), docks)
    };
    t.policy.knobs.on("early-miner")
        && !t.map.atlas.oil_only
        && !m.selling
        && docks > 0
        && !role_codes(t.book, Role::Miner)
            .iter()
            .any(|c| p.requested(c))
        && m.active < goal
        && (staff > HANDS || calm(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR_AWAY: Look = Look {
        frame: 2_000,
        seen: false,
        way: Some(100),
        crowd: 2,
        near: 0,
    };

    #[test]
    fn a_distant_rival_with_a_handful_of_soldiers_is_no_reason_for_insurance() {
        assert!(quiet(FAR_AWAY));
        assert!(quiet(Look {
            frame: UNTIL - 1,
            seen: true,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn on_a_long_way_the_yard_needs_no_news_to_leave() {
        // The dog did not come through, and its time is over.
        let silent = Look {
            frame: NEWS + 1_000,
            way: Some(LONG),
            ..FAR_AWAY
        };
        assert!(unreachable(silent) && !quiet(silent));
        for l in [
            Look {
                frame: UNTIL,
                ..silent
            },
            Look {
                way: Some(LONG - 1),
                ..silent
            },
            Look {
                way: None,
                ..silent
            },
            Look {
                crowd: HANDFUL,
                ..silent
            },
            Look { near: 3, ..silent },
        ] {
            assert!(!unreachable(l), "{l:?}");
        }
    }

    #[test]
    fn workers_come_until_the_last_that_pays() {
        let tanks_seen = Look {
            frame: LATE - 1,
            seen: true,
            ..FAR_AWAY
        };
        assert!(prospers(tanks_seen) && !quiet(tanks_seen));
        for l in [
            Look {
                frame: LATE,
                ..FAR_AWAY
            },
            Look {
                near: 3,
                ..FAR_AWAY
            },
            Look {
                crowd: HANDFUL,
                ..FAR_AWAY
            },
            Look {
                way: Some(FAR - 1),
                ..FAR_AWAY
            },
        ] {
            assert!(!prospers(l), "{l:?}");
        }
    }

    #[test]
    fn a_crowd_or_a_short_way_brings_the_usual_insurance_back() {
        assert!(!quiet(Look {
            crowd: HANDFUL,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            way: Some(FAR - 1),
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            near: 3,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            way: None,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn a_dog_that_never_arrives_does_not_leave_the_yard_open() {
        assert!(quiet(Look {
            frame: NEWS - 1,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            frame: NEWS,
            ..FAR_AWAY
        }));
        assert!(!quiet(Look {
            frame: UNTIL,
            seen: true,
            ..FAR_AWAY
        }));
    }

    #[test]
    fn the_first_tank_waits_for_one_worker_and_the_second_for_a_crew() {
        assert_eq!(hands(0, 1), 2);
        assert_eq!(hands(0, 2), 2, "the yard must leave");
        assert_eq!(hands(1, 1), 2, "one dock feeds two");
        assert_eq!(hands(1, 2), HANDS);
        assert_eq!(hands(3, 3), HANDS);
    }
}
