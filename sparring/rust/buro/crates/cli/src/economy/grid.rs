//! Robot tanks stop wherever they stand as soon as the base lacks a single
//! unit of power, and a scratched power plant already delivers less. A game
//! was lost that way: ten units short, and six robots watched two crippled
//! destroyers sink the yard. The island therefore keeps a reserve as long as
//! robots depend on it, and it gives up a lesser house when that is not enough.
//! One at a time: the current comes back only when the sale is through. Four
//! houses went in four steps that way, among them both refineries.
use super::*;
use crate::{combat::Activity, investment::Investment, production::Production, strategic::price};

const ROBOT: &[&str] = &["ROBO"];
/// Robots that are worth a reserve.
const FEW: usize = 2;
/// Power that a plant may lose before the robots stop.
const RESERVE: i32 = 100;
/// Percent from which a plant in the queue is worth waiting for.
const SOON: i32 = 60;

/// Whether another plant is needed for the robots.
fn thin(robots: usize, surplus: i32) -> bool {
    robots >= FEW && surplus < RESERVE
}

/// Whether something has to go right now. `coming` is the progress of the
/// plant in the queue.
fn dark(robots: usize, surplus: i32, coming: Option<i32>) -> bool {
    robots >= FEW && surplus < 0 && coming.is_none_or(|p| p < SOON)
}

/// Kinds of which one is enough for a while. The refinery pays for the plant.
fn spares(kind: Kind, calm: bool) -> bool {
    matches!(kind, Kind::Factory | Kind::Barracks) || kind == Kind::Refinery && !calm
}

/// The house to give up. Keep missile cover if any other sale is enough.
/// The last site may still go if the alternative is a complete blackout.
fn victim(shortage: i32, houses: &[(i32, i32, bool)]) -> Option<usize> {
    houses
        .iter()
        .enumerate()
        .filter(|(_, (drain, ..))| *drain >= shortage)
        .min_by_key(|(i, (_, price, protects))| (*protects, *price, *i))
        .map(|x| x.0)
}

pub(super) fn plant<'w>(t: &Turn<'w, '_>) -> Option<&'w str> {
    kind_codes(t.book, Kind::Power)
        .into_iter()
        .filter(|c| {
            t.w.offers
                .iter()
                .any(|o| o["kind"] == "produce" && text(o, "type") == *c)
        })
        .min_by_key(|c| {
            let s = t.book.get(c, "building", 0, None);
            if s.cost_known && s.price > 0 && s.power > 0 {
                s.price
            } else {
                i32::MAX
            }
        })
}

/// Current that can safely go to discretionary technology. A gun in the
/// parallel defence lane may finish before the radar. Never borrow from a
/// power plant until the observed grid actually includes it.
pub(super) fn guarded_slack(t: &Turn) -> Option<i32> {
    let mut spare = t.w.surplus?;
    let mut guarded = false;
    for q in list(t.w.view, "production") {
        if q["category"] == "defense" && matches!(text(q, "state"), "ready" | "building" | "paused")
        {
            let code = text(q, "type");
            guarded |= t.book.facts(code).is_powered_defense;
            spare = spare.saturating_add(t.book.get(code, "building", 0, None).power.min(0));
        }
    }
    (guarded
        || t.w
            .bases
            .iter()
            .any(|b| b.hp != Some(0) && t.book.facts(b.code).is_powered_defense))
    .then_some(spare)
}

/// Only optional technology may be deferred here. Basic production and
/// emergency recovery are evaluated by their own requests.
pub(super) fn disconnects(t: &Turn, spare: Option<i32>, code: &str) -> bool {
    spare.is_some_and(|s| {
        matches!(t.book.kind(code), Kind::Radar | Kind::Lab) && {
            let load = t.book.get(code, "building", 0, None).power;
            load < 0 && s.saturating_add(load) < 0
        }
    })
}

/// Keep the same reserve when booking a long build as when it is standing.
/// A lab that consumed the spare current once forced an immediate sale of
/// the last missile site. No legal plant offer means no reservation.
pub(super) fn before<'w>(t: &Turn<'w, '_>, code: &str) -> Option<&'w str> {
    if !t.policy.knobs.on("robot-power")
        || !matches!(t.book.kind(code), Kind::Lab | Kind::Radar | Kind::Dock)
    {
        return None;
    }
    let power = t.book.get(code, "building", 0, None).power;
    if power < 0 && thin(t.w.count(ROBOT), t.w.surplus?.saturating_add(power)) {
        plant(t)
    } else {
        None
    }
}

/// Sells what has to go and returns the plant to order.
pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) -> Option<String> {
    let surplus = t.w.surplus?;
    let robots = t.w.count(ROBOT);
    if !t.policy.knobs.on("robot-power") || !harbour::active(t) || !thin(robots, surplus) {
        return None;
    }
    let coming = list(t.w.view, "production")
        .iter()
        .filter(|q| t.book.kind(text(q, "type")) == Kind::Power)
        .map(|q| num(q, "progress").unwrap_or(0))
        .max();
    let calm = t.policy.knobs.on("one-sale");
    if dark(robots, surplus, coming) && m.recovering().is_none() && (!calm || p.settled(t.w.frame))
    {
        // The fleet and the robots themselves need these.
        let spare = |b: &&Object| {
            let kind = t.book.kind(b.code);
            let twice = spares(kind, calm) && count_kind(t.w, t.book, kind) > 1;
            (twice || kind == Kind::Defense) && !a.retiring.contains(&b.pos)
        };
        let houses: Vec<_> = (t.w.bases.iter().filter(spare))
            .filter_map(|&b| {
                let s = t.book.profile(b);
                let order = t.w.actions(b).find(|x| x["kind"] == "sell")?;
                (s.power < 0).then(|| (order, (-s.power, price(s), flak::protects(t, b.code))))
            })
            .collect();
        let costs: Vec<_> = houses.iter().map(|x| x.1).collect();
        if let Some(i) = victim(-surplus, &costs) {
            out.push((251, Offered(houses[i].0)));
            a.events.push("grid_sale");
        }
    }
    plant(t).filter(|_| coming.is_none()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn robots_ask_for_a_reserve_before_the_lights_go_out() {
        assert!(thin(FEW, RESERVE - 1) && !thin(FEW, RESERVE));
        assert!(!thin(FEW - 1, -50), "nobody depends on it");
        assert!(!dark(6, 40, None), "it still works");
        assert!(dark(6, -10, None) && dark(6, -10, Some(10)));
        assert!(!dark(6, -10, Some(SOON)), "the plant is almost there");
        assert!(!dark(1, -10, None));
    }

    #[test]
    fn the_refinery_stays() {
        assert!(!spares(Kind::Refinery, true) && spares(Kind::Refinery, false));
        assert!(spares(Kind::Factory, true) && spares(Kind::Barracks, true));
        assert!(!spares(Kind::Lab, true) && !spares(Kind::Dock, true));
    }

    #[test]
    fn the_cheapest_sufficient_house_goes() {
        // A cannon, a battery and a second refinery.
        let houses = [(100, 2_000, false), (50, 1_000, false), (50, 2_000, false)];
        assert_eq!(victim(10, &houses), Some(1));
        assert_eq!(victim(60, &houses), Some(0), "the battery is too small");
        assert_eq!(victim(150, &houses), None, "no single one is enough");
        assert_eq!(victim(10, &[]), None);
    }

    #[test]
    fn protect_the_umbrella_only_while_other_sales_keep_the_lights_on() {
        let mut choices = [(50, 1000, true), (25, 2000, false)];
        assert_eq!(victim(10, &choices), Some(1), "keep the missile site");
        assert_eq!(
            victim(26, &choices),
            Some(0),
            "no other way to restore power"
        );
        assert_eq!(victim(51, &choices), None);
        choices[0].2 = false;
        assert_eq!(victim(10, &choices), Some(0), "covered by other sites");
    }
}
