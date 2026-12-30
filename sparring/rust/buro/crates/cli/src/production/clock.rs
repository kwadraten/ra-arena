use super::*;
use crate::rules::{Book, Kind, Stats};

pub(super) fn stage(percent: i32) -> Option<u32> {
    let pct = u32::try_from(percent).ok().filter(|&v| v <= 100)?;
    let p = (54 * pct).div_ceil(100);
    (100 * p / 54 == pct).then_some(p)
}

pub(super) fn debt(price: i32, step: u32) -> i32 {
    buro_strategy::production::unpaid(price, step)
}

// Round to the earliest possible next payment. A reset changes the next period,
// not the already ticking due time. A new order must wait a complete cycle.
pub(super) fn due(price: i32, step: u32, period: u32, frames: u32, new: bool) -> i32 {
    if frames == 0 {
        return 0;
    }
    if period == 0 {
        return debt(price, step);
    }
    let steps = if new {
        frames / period
    } else {
        frames.div_ceil(period)
    };
    debt(price, step) - debt(price, step.saturating_add(steps))
}

pub(super) fn lane(category: &str) -> &str {
    if category == "defense" {
        "building"
    } else {
        category
    }
}

pub(super) fn factory(book: &Book, code: &str) -> &'static str {
    let s = book.get(code, "building", 0, None);
    if book.known(code) {
        return s.factory;
    }
    match book.kind(code) {
        Kind::ConYard => "building",
        Kind::Factory => "vehicle",
        Kind::Barracks => "infantry",
        // The fallback catalog does not yet carry dock or aircraft producer
        // lanes; these code priors stay until that catalog refinement lands.
        _ => crate::knowledge::fallback_lane(code).unwrap_or(""),
    }
}

pub(super) fn benefit(turn: &Turn, code: &str) -> i32 {
    if !turn.book.known(code)
        && let Some(benefit) = crate::knowledge::fallback_benefit(code)
    {
        benefit
    } else {
        turn.book
            .get(code, "building", 0, None)
            .units_cost
            .clamp(0, 10000)
    }
}

pub(super) fn quote(turn: &Turn, code: &str, cat: &str) -> Option<i32> {
    let s = turn.book.get(code, cat, 0, None);
    if !s.cost_known {
        return None;
    }
    let mut price = i64::from(s.price);
    if matches!(cat, "vehicle" | "naval") {
        for o in &turn.w.bases {
            price = (price * i64::from(benefit(turn, o.code)) / 1000).min(1_000_000);
        }
    }
    Some(price as i32)
}

pub(super) fn power(turn: &Turn) -> (i32, i32) {
    let e = &turn.w.view["economy"];
    (
        num(e, "powerOutput").unwrap_or(0).max(0),
        num(e, "powerDrain").unwrap_or(0).max(0),
    )
}

pub(super) fn cycle(
    turn: &Turn,
    s: Stats,
    category: &str,
    extra: usize,
    (out, drain): (i32, i32),
) -> u32 {
    let facilities = turn
        .w
        .bases
        .iter()
        .filter(|o| factory(turn.book, o.code) == lane(category))
        .count()
        .saturating_add(extra);
    period_for(turn.book, s, facilities, (out, drain))
}
