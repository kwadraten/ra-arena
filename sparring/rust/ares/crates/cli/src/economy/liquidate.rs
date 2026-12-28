//! The end of the ore. Both armies are what they are now, and the one that adds
//! a few more tanks ends the game. A lab, a second factory or a dock without
//! ore adds nothing any more, but the yard still pays half of its price.
use super::*;
use crate::{combat::Activity, production::Production};

/// A purse that buys the next tank needs no sale.
const PURSE: i32 = 900;

/// Frames that the last houses may hold out before houses of ours are sold.
const SWEEP: u32 = 3_000;

/// Whether what is left of the enemy has held out for too long. One power plant
/// behind eight soldiers once cost twenty thousand frames, because two derricks
/// pay for a robot only now and then, and each came alone. The lab and the
/// second refinery buy a whole group at once.
pub(super) fn clearing(t: &Turn) -> bool {
    t.policy.knobs.on("last-sale")
        && harbour::active(t)
        && storms(
            t.map.atlas.finale,
            t.w.frame,
            t.w.count(&["ROBO"]),
            t.w.count(&["GAROBO"]) > 0,
        )
}

fn storms(since: Option<u32>, now: u32, robots: usize, control: bool) -> bool {
    control
        && robots < crate::airsea::landing::CREW
        && since.is_some_and(|at| now.saturating_sub(at) >= SWEEP)
}

/// The order of sale, or nothing for what the base still needs. `left` is the
/// number of buildings of that kind.
fn rank(kind: Kind, left: usize) -> Option<u8> {
    match kind {
        Kind::Refinery if left > 1 => Some(0),
        Kind::Lab => Some(1),
        Kind::Factory if left > 1 => Some(2),
        Kind::Radar => Some(3),
        _ => None,
    }
}

/// What a house without income still buys.
fn wanted(kind: Kind, miner: bool, short: bool) -> bool {
    match kind {
        Kind::Other | Kind::Defense => !miner,
        Kind::Power => short,
        _ => false,
    }
}

/// Whether the house lives on its last credits.
pub(super) fn over(t: &Turn, p: &Production) -> bool {
    // Without a refinery nobody earns anything, whatever lies in the field.
    t.policy.knobs.on("liquidate") && (p.dry(t.w.frame) || clearing(t)) && !lifeline::cut(t)
}

pub(super) fn keeps(t: &Turn, code: &str) -> bool {
    harbour::vital(t, t.book.kind(code))
        || wanted(
            t.book.kind(code),
            t.book.has_role(code, Role::Miner),
            t.w.surplus.is_some_and(|v| v < 0),
        )
}

/// Sells one building at a time, and stops as soon as a tank can be paid.
pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    if !over(t, p) || m.recovering().is_some() || m.selling || !industry::calm(t) {
        return;
    }
    // Credits in an unfinished lab come back in full.
    for q in list(t.w.view, "production") {
        if matches!(text(q, "category"), "building")
            && !keeps(t, text(q, "type"))
            && !a.colony.wants(text(q, "type"))
            && let Some(x) = t.w.offers.iter().find(|x| {
                x["kind"] == "cancel" && x["category"] == q["category"] && x["type"] == q["type"]
            })
        {
            out.push((226, Offered(x)));
            a.events.push("dry_cancel");
        }
    }
    if !p.settled(t.w.frame)
        || t.w.cash.is_none_or(|c| c >= PURSE)
        || t.w.count_codes(t.book.codes_of_kind(Kind::Factory)) == 0
    {
        return;
    }
    let sale =
        t.w.bases
            .iter()
            .filter(|b| !a.retiring.contains(&b.pos) && !a.colony.holds(b.pos))
            .filter_map(|&b| {
                let kind = t.book.kind(b.code);
                // Without their centre the robots stand still.
                if harbour::vital(t, kind) || b.code == "GAROBO" {
                    return None;
                }
                let rank = rank(kind, count_kind(t.w, t.book, kind))?;
                t.book.refund(t.book.profile(b)).filter(|&n| n > 0)?;
                let order = t.w.actions(b).find(|x| x["kind"] == "sell")?;
                Some((rank, b.hp.unwrap_or(100), b.pos, order))
            })
            .min_by_key(|x| (x.0, x.1, x.2));
    if let Some((.., order)) = sale {
        out.push((227, Offered(order)));
        a.events.push("dry_sale");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_factory_and_the_last_dock_stay() {
        assert_eq!(rank(Kind::Refinery, 1), None);
        assert_eq!(rank(Kind::Refinery, 2), Some(0));
        assert_eq!(rank(Kind::Factory, 1), None);
        assert_eq!(rank(Kind::Factory, 2), Some(2));
        for kind in [Kind::ConYard, Kind::Power, Kind::Barracks, Kind::Defense] {
            assert_eq!(rank(kind, 3), None, "{kind:?}");
        }
        assert!(
            rank(Kind::Lab, 1) < rank(Kind::Radar, 1),
            "a lab needs a radar"
        );
    }

    #[test]
    fn houses_go_for_the_last_storm_only_when_it_takes_too_long() {
        let at = Some(30_000);
        assert!(storms(at, 30_000 + SWEEP, 4, true));
        assert!(!storms(at, 29_999 + SWEEP, 4, true), "robots try it first");
        assert!(!storms(None, 90_000, 4, true), "the enemy still builds");
        assert!(!storms(at, 90_000, 14, true), "a full group is enough");
        assert!(!storms(at, 90_000, 4, false), "nothing to buy for it");
    }

    #[test]
    fn only_fighters_and_missing_power_are_bought() {
        assert!(wanted(Kind::Other, false, false));
        assert!(!wanted(Kind::Other, true, false), "nothing to harvest");
        assert!(wanted(Kind::Power, false, true));
        assert!(!wanted(Kind::Power, false, false));
        assert!(!wanted(Kind::Refinery, false, false));
        assert!(!wanted(Kind::Lab, false, true));
    }
}
