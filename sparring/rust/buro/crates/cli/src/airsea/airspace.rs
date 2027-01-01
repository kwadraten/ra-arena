//! Admit new heavy aircraft only while there is a plausible way to use
//! them. This is an estimate of a new sortie, not an order to stop a
//! factory, cancel a paid airframe or fire on a remembered building.
use super::*;
use crate::knowledge::HEAVY_AIR_CODES;

/// Shared by the nomination lists and scheduler of one decision.
#[derive(Default)]
pub(crate) struct Airspace {
    withheld: Vec<&'static str>,
}

pub(super) fn valuable(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::ConYard
            | Kind::Factory
            | Kind::Power
            | Kind::Lab
            | Kind::Dock
            | Kind::Refinery
            | Kind::Barracks
            | Kind::Superweapon
            | Kind::Radar
    )
}

impl Airspace {
    pub(crate) fn assess(t: &Turn) -> Self {
        let mut result = Self::default();
        if !t.policy.knobs.on("air-cover") {
            return result;
        }
        for &code in HEAVY_AIR_CODES {
            if !t
                .w
                .offers
                .iter()
                .any(|a| a["kind"] == "produce" && a["type"] == code)
            {
                continue;
            }
            let s = t.book.get(code, "vehicle", 0, None);
            if s.air && s.body_known && s.full > 1 && s.speed > 0 && closed(t, &s) {
                result.withheld.push(code);
            }
        }
        result
    }

    pub(crate) fn admits(&self, code: &str) -> bool {
        !self.withheld.contains(&code)
    }
}

fn closed(t: &Turn, s: &Stats) -> bool {
    let mut factories =
        t.w.bases
            .iter()
            .filter(|b| b.hp != Some(0) && t.book.kind(b.code) == Kind::Factory)
            .map(|b| b.pos);
    let Some(first) = factories.next() else {
        return false;
    };
    let origins = std::iter::once(first).chain(factories).take(3);
    let mut visible = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0) && valuable(t.book.kind(e.object.code)))
        .map(|e| e.center())
        .peekable();
    let recent = t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| {
            c.fixed
                && c.health > 0
                && c.quality >= 50
                && c.seen < t.w.frame
                && !t.map.visible(c.cell)
                && valuable(t.book.kind(&c.code))
        })
        .map(|c| c.cell);
    // A denied strike cannot switch to a building in fog. Preserve the
    // first airframe and reconnaissance when there is no visible objective.
    // Price the new aircraft even if the existing one is hurt or assigned.
    let repeat = visible.peek().is_some()
        && t.w.units.iter().any(|&u| {
            u.hp != Some(0) && HEAVY_AIR_CODES.contains(&u.code) && crate::operations::is_ours(t, u)
        });
    let fallback = (!repeat).then_some(recent).into_iter().flatten();
    // A single survivable approach is enough for another purchase. Bound
    // repeated weapon queries in a crowded late game.
    let mut checked = 0;
    for goal in visible.chain(fallback).take(12) {
        if origins
            .clone()
            .any(|from| !hazardous_air_route(t, from, goal, s, s.full))
        {
            return false;
        }
        checked += 1;
    }
    // No objective is evidence neither for nor against an open route. Let
    // the first airframe support ground troops, but ask for a confirmed
    // opportunity before buying a second one into known enemy air defence.
    // A clear flank or a new observation of an empty area lifts the hold.
    checked > 0 || t.w.count(HEAVY_AIR_CODES) > 0 && super::cover::screened(t, s)
}
