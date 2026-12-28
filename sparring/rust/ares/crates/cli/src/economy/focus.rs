//! One finished item is worth more than three half-built ones. The engine
//! draws money for every open queue at once, so an empty purse leaves a
//! factory at eighty percent and a coil at sixty while the enemy walks in.
//! As long as the cash does not cover all open work, only the most useful
//! items that it does cover keep running and the others are held.
use super::*;
use crate::{
    combat::Activity,
    investment::Investment,
    rules::{Kind, Role},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line {
    /// Credits the item still needs.
    rest: i32,
    /// How urgent one credit of it is.
    weight: i32,
    /// Only the last coins are missing.
    nearly: bool,
}

/// Cheap items would always go first and starve the rest of the list.
const FLOOR: i32 = 500;
/// Percentage from which an item is finished first. A hovercraft that lacked 36
/// credits blocked the slip for 12,000 frames, with a dolphin behind it.
pub(super) const NEARLY: i32 = 80;
/// Money beyond the covered items that is worth starting another one with.
/// It pays for the next tank of a line that is about to finish one. With less
/// the seventh robot of the first crossing came 600 frames late.
const SPARE: i32 = 800;

/// The second refinery beats any single tank. With the usual weight every new
/// tank of an endless line came first, and it stood paused for 6,000 frames.
const DOCK: i32 = 12;

/// Which lines keep running. The first one always does: every credit that
/// arrives has a destination. With `margin` the money left over by the lines
/// that are covered starts the next one, even if it cannot be finished yet.
/// Otherwise one dear item that waits for its full price leaves the purse
/// full and every line behind it idle.
fn choose(lines: &[Line], cash: i32, margin: bool) -> Vec<bool> {
    let total = lines
        .iter()
        .fold(0_i32, |sum, l| sum.saturating_add(l.rest.max(0)));
    if lines.len() < 2 || cash >= total {
        return vec![true; lines.len()];
    }
    let mut order = (0..lines.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| {
        let l = lines[i];
        let rest = if l.nearly { l.rest } else { l.rest.max(FLOOR) };
        (rest / l.weight.max(1), i)
    });
    let mut runs = vec![false; lines.len()];
    let mut spent = 0_i32;
    for (n, i) in order.into_iter().enumerate() {
        let left = cash.saturating_sub(spent);
        spent = spent.saturating_add(lines[i].rest.max(0));
        runs[i] = n == 0 || spent <= cash || margin && left >= SPARE;
    }
    runs
}

pub(super) fn weight(t: &Turn, m: &Investment, code: &str, category: &str, pressed: bool) -> i32 {
    if let Some(rank) = harbour::weight(t, m, code) {
        return rank;
    }
    let s = t.book.get(code, category, 0, None);
    let (hot, calm) = match t.book.kind(code) {
        Kind::Power if t.w.surplus.is_some_and(|v| v < 0) => (9, 9),
        Kind::Refinery if count_kind(t.w, t.book, Kind::Refinery) == 0 => (9, 9),
        _ if crate::raiders::urgent(t, code) || crate::swarm::urgent(t, code) => (8, 8),
        _ if armor::urgent(t, code) => (8, 8),
        _ if m.landing_gun() == Some(code) => (9, 9),
        _ if armor::pending(t, code) => (5, 5),
        Kind::Refinery
            if !t.map.atlas.oil_only
                && match count_kind(t.w, t.book, Kind::Refinery) {
                    1 => t.policy.knobs.on("dock-turn"),
                    2 | 3 => t.policy.knobs.on("long-floor"),
                    _ => false,
                } =>
        {
            (2, DOCK)
        }
        Kind::Refinery => (2, 4),
        Kind::Radar if t.policy.knobs.on("radar-claim") && specialist::blind(t) => (6, 6),
        Kind::Radar if crate::airsea::urgent(t, code) => (4, 6),
        Kind::Factory => (3, 4),
        Kind::Radar => (4, 1),
        Kind::Barracks => (4, 3),
        Kind::Repair => (1, 4),
        _ if t.book.has_role(code, Role::Miner) && m.active == 0 => (9, 9),
        _ if t.book.has_role(code, Role::Miner) => (1, 4),
        _ if specialist::is_choice(t, code) => (6, 2),
        _ if crate::outpost::fortify::rampart(t, m, code) => (8, 8),
        _ if crate::airsea::urgent(t, code) => (3, 7),
        _ if category == "vehicle" && s.primary.base > 0 => (3, 3),
        _ if category == "infantry" => (2, 1),
        _ if s.primary.base > 0 => (3, 1),
        _ => (1, 1),
    };
    if pressed { hot } else { calm }
}

/// Whether a line may take money while a purse is set aside. `cash` is what is
/// left beyond the purse. The gun it is meant for always may.
fn spends(purse: i32, cash: i32, gun: bool) -> bool {
    purse == 0 || cash > 0 || gun
}

/// Whether the queue works on this item.
fn line_has(t: &Turn, category: &str, code: &str) -> bool {
    list(t.w.view, "production")
        .iter()
        .any(|q| text(q, "category") == category && text(q, "type") == code)
}

/// Holds and releases queues. Returns the categories that may run, or nothing
/// if the usual rules apply.
pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    a: &mut Activity,
    out: &mut Plan<'a>,
) -> Option<Vec<&'a str>> {
    if !t.policy.knobs.on("queue-focus") || m.recovering().is_some() || m.selling {
        return None;
    }
    let purse = m.landing_purse();
    let cash = t.w.cash? - purse;
    // The label of the opening outlives the rush. Growth asks for workers as
    // soon as the odds at home are even, and then they must not wait here.
    let pressed = (m.imminent || industry::pressed(t)) && !industry::lull(t);
    let open = list(t.w.view, "production")
        .iter()
        .filter(|q| matches!(text(q, "state"), "building" | "paused"))
        .filter_map(|q| {
            let (code, category) = (text(q, "type"), text(q, "category"));
            let s = t.book.get(code, category, 0, None);
            (s.cost_known && s.price > 0).then(|| {
                let done = num(q, "progress").unwrap_or(0);
                let line = Line {
                    rest: specialist::rest(s.price, Some(done)),
                    weight: if a.colony.wants(code) {
                        9
                    } else {
                        weight(t, m, code, category, pressed)
                    },
                    nearly: done >= NEARLY && t.policy.knobs.on("queue-finish"),
                };
                (category, line)
            })
        })
        .collect::<Vec<_>>();
    let runs = choose(
        &open.iter().map(|x| x.1).collect::<Vec<_>>(),
        cash,
        t.policy.knobs.on("queue-margin"),
    );
    let mut free = Vec::new();
    for ((category, _), run) in open.into_iter().zip(runs) {
        let gun = m.landing_gun().is_some_and(|c| line_has(t, category, c));
        if run && spends(purse, cash, gun) {
            free.push(category);
            continue;
        }
        if let Some(x) =
            t.w.offers
                .iter()
                .find(|x| x["kind"] == "hold" && text(x, "category") == category)
        {
            out.push((225, Offered(x)));
            a.events.push("queue_held");
        }
    }
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn line(rest: i32, weight: i32) -> Line {
        Line {
            rest,
            weight,
            nearly: false,
        }
    }

    #[test]
    fn the_last_coins_come_before_a_fresh_start() {
        // A hovercraft at 96 percent against the stream of robots.
        let boat = Line {
            nearly: true,
            ..line(36, 1)
        };
        assert_eq!(choose(&[line(600, 4), boat], 20, true), [false, true]);
        assert_eq!(
            choose(&[line(600, 4), line(36, 1)], 20, true),
            [true, false]
        );
        // A dear building of little use still waits, even near its end.
        let coil = Line {
            nearly: true,
            ..line(400, 1)
        };
        assert_eq!(choose(&[line(600, 4), coil], 20, true), [true, false]);
    }

    #[test]
    fn only_the_gun_takes_from_the_purse_of_the_new_yard() {
        assert!(spends(0, 0, false), "the usual rules");
        assert!(!spends(500, 0, false) && !spends(500, -400, false));
        assert!(spends(500, 100, false) && spends(500, -400, true));
    }

    #[test]
    fn a_full_purse_runs_everything() {
        let all = [line(2_000, 3), line(900, 3), line(100, 1)];
        assert_eq!(choose(&all, 3_000, true), [true, true, true]);
        assert_eq!(choose(&all[..1], 0, true), [true], "nothing to choose");
        assert!(choose(&[], 0, true).is_empty());
    }

    #[test]
    fn an_empty_purse_finishes_the_nearest_useful_item() {
        // The factory at eighty percent against the coil that just began.
        let two = [line(400, 3), line(1_400, 3)];
        assert_eq!(choose(&two, 0, true), [true, false]);
        assert_eq!(choose(&two, 1_000, false), [true, false]);
        assert_eq!(choose(&two, 600, true), [true, false], "too little is left");
        assert_eq!(choose(&two, 1_800, true), [true, true]);
    }

    #[test]
    fn a_stream_of_cheap_soldiers_does_not_starve_a_specialist() {
        let two = [line(100, 2), line(600, 6)];
        assert_eq!(choose(&two, 0, true), [false, true]);
    }

    #[test]
    fn urgency_beats_a_smaller_rest() {
        let two = [line(1_800, 9), line(500, 1)];
        assert_eq!(choose(&two, 100, true), [true, false]);
    }

    #[test]
    fn a_dear_item_does_not_lock_up_the_purse() {
        // A cannon almost done, a refinery and a destroyer.
        let all = [line(340, 3), line(2_000, 4), line(930, 1)];
        assert_eq!(choose(&all, 1_900, false), [true, false, false]);
        assert_eq!(choose(&all, 1_900, true), [true, true, false]);
        // The cannon keeps its money when the refinery has eaten the rest.
        assert_eq!(choose(&all, 500, true), [true, false, false]);
        assert_eq!(
            choose(&all, 2_700, true),
            [true, true, false],
            "the next tank"
        );
        assert_eq!(choose(&all, 3_200, true), [true, true, true]);
    }
}
