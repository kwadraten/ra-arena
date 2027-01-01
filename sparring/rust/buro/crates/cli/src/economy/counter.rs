//! Picks the vehicle that trades best against an infantry crowd. The usual
//! line assumes tank battles, yet a cannon spends its shells on single
//! soldiers. Values follow the square law: one unit is worth the root of its
//! damage rate times the time it survives, per credit.
use super::*;
use crate::rules::Stats;
use std::collections::BTreeMap;

/// Fewer soldiers are an escort, not a crowd.
const CROWD: usize = 10;

/// Admission alone grants no order. The detailed exchange check below
/// still requires a fresh target, a favourable matchup and a free slot.
pub(super) fn screening(t: &Turn) -> bool {
    t.policy.knobs.on("crowd-counter")
        && t.intel
            .knowledge
            .primary_entry()
            .is_some_and(|(_, e)| e.foot >= CROWD)
}

#[derive(Clone, Copy, Debug)]
struct Duel {
    /// Damage per 1000 frames against one soldier.
    rate: i64,
    /// Blast radius in leptons.
    splash: i32,
    body: i64,
    /// Damage per 1000 frames taken from one soldier.
    taken: i64,
    price: i64,
}

/// Soldiers stand shoulder to shoulder, so a blast of one cell reaches
/// about three of them.
fn volley(d: Duel) -> i64 {
    let reached = 100 + i64::from(d.splash.clamp(0, 256)) * 200 / 256;
    d.rate.saturating_mul(reached) / 100
}

/// Square-law value per 1000 credits.
fn exchange(d: Duel) -> i64 {
    if d.rate <= 0 || d.body <= 0 || d.price <= 0 {
        return 0;
    }
    let survival = d.body * 1000 / d.taken.max(1);
    let square = volley(d).saturating_mul(survival);
    square.max(0).isqrt() * 1000 / d.price
}

fn duel(s: Stats, soldier: &Stats) -> Duel {
    Duel {
        rate: crate::valuation::output(s, soldier),
        splash: s.hit(soldier).splash,
        body: i64::from(s.full),
        taken: crate::valuation::output(*soldier, &s),
        price: i64::from(crate::strategic::price(s)),
    }
}

/// Number of counter units for a crowd, or zero if armor is the real threat.
fn quota(foot: usize, soldier_price: i64, field: i64) -> usize {
    if foot < CROWD || foot as i64 * soldier_price * 2 < field {
        return 0;
    }
    foot.div_ceil(6).clamp(2, 8)
}

/// A transport with its own blast weapon can screen a line without being
/// part of it. Test the uncrewed gun against this soldier. A worker with a
/// self-defense gun is unavailable to the combat controller.
fn candidate(t: &Turn, code: &str, soldier: &Stats) -> Option<i64> {
    let s = t.book.get(code, "vehicle", 0, None);
    if !s.cost_known
        || !s.body_known
        || s.price <= 0
        || s.speed <= 0
        || !crate::combat::combatant(t.book, code)
    {
        return None;
    }
    let d = duel(s, soldier);
    let screen = t.book.facts(code).is_crew_carrier
        && !s.organic
        && !s.demolition
        && !s.primary.suicide
        && !s.secondary.suicide
        && d.splash > 0;
    (d.rate > 0 && (screen || crate::valuation::line(s, "vehicle"))).then(|| exchange(d))
}

fn crowd(t: &Turn) -> Option<(Stats, usize)> {
    let (owner, enemy) = t.intel.knowledge.primary_entry()?;
    // A distant crowd cannot claim a vehicle for a different fight at home.
    if t.intel.targets.iter().any(|e| {
        e.enemy
            && e.danger > 0
            && !e.stats.building
            && e.object.hp != Some(0)
            && (e.object.category != "infantry"
                || e.stats.air
                || text(e.object.raw, "owner") != owner)
            && crate::memory::in_striking_distance(t.w.home, e.center(), e.stats)
    }) {
        return None;
    }
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &t.intel.knowledge.contacts {
        if c.owner == owner && c.category == "infantry" && !c.fixed && c.health > 0 {
            *kinds.entry(c.code.as_str()).or_default() += 1;
        }
    }
    // Memory expires contacts. Keep its owner and ground/air distinction
    // when choosing both the opponent's weapon and the size of the crowd.
    kinds.retain(|code, _| {
        let s = t.book.get(code, "infantry", 0, None);
        !s.air && !s.aircraft && s.cost_known && s.body_known && s.guns(false).next().is_some()
    });
    let foot = enemy.foot.min(kinds.values().sum());
    let (code, _) = kinds.into_iter().max_by_key(|(code, n)| (*n, *code))?;
    let soldier = t.book.get(code, "infantry", 0, None);
    let wanted = quota(
        foot,
        i64::from(crate::strategic::price(soldier)),
        enemy.field,
    );
    (wanted != 0).then_some((soldier, wanted))
}

pub(super) fn request(t: &Turn, line: Option<&str>) -> Option<(u8, String)> {
    if !screening(t) {
        return None;
    }
    let (soldier, wanted) = crowd(t)?;
    let value = |code: &str| candidate(t, code, &soldier);
    let (best, code) =
        t.w.offers
            .iter()
            .filter(|a| a["kind"] == "produce" && text(a, "category") == "vehicle")
            .map(|a| text(a, "type"))
            .filter_map(|code| Some((value(code)?, code)))
            .max()?;
    // A small edge is not worth a line that is weak against everything else.
    let usual = line.and_then(value).unwrap_or(0);
    (best * 10 > usual * 13 && t.w.count(&[code]) < wanted).then(|| (236, code.to_owned()))
}

/// Before the first offshore income the island has a single ordinary
/// vehicle slot. Insure against a transport or aircraft only when the
/// cheaper mobile gun also beats the line cannon against basic infantry
/// of every known faction. Visible armour always keeps the direct counter.
pub(super) fn coast_guard(t: &Turn, line: &str) -> Option<&'static str> {
    if !t.policy.megawealth()
        || !t.policy.knobs.on("crowd-counter")
        || !crate::airsea::shore_guard(t)
        || t.w.count(TANK) > 0
        || t.w.count(crate::airsea::FERRY_SUPPORT) > 0
        || t.w.count_codes(t.book.codes_of_kind(Kind::Oil)) > 0
        || t.w.count(crate::airsea::TRANSPORT) == 0
        // A lone light vehicle disappears rapidly under massed rifles.
        // One live local post must already be taking its share of fire.
        || !t.w.bases.iter().any(|&b| {
            b.pos.d(t.w.home) <= 18 * 18 && crate::shelters::armed(t, b)
                .is_some_and(|post| post.guns(false).next().is_some())
        })
        || t.intel.targets.iter().any(|e| {
            e.enemy
                && e.object.category == "vehicle"
                && !e.stats.air
                && !e.stats.naval
                && e.object.hp != Some(0)
        })
    {
        return None;
    }
    let tank = t.book.get(line, "vehicle", 0, None);
    if !tank.cost_known || !tank.body_known || tank.price <= 0 {
        return None;
    }
    let score = |code: &'static str| {
        if !t
            .w
            .offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["category"] == "vehicle" && a["type"] == code)
        {
            return None;
        }
        let s = t.book.get(code, "vehicle", 0, None);
        if s.price >= tank.price || crate::valuation::air_dps(s) <= 0 {
            return None;
        }
        let mut worst = None;
        for &c in crate::knowledge::BASIC_INFANTRY_CODES {
            let foot = t.book.get(c, "infantry", 0, None);
            if !foot.body_known || !foot.armed_on_ground() {
                continue;
            }
            let alt = candidate(t, code, &foot)?;
            let ordinary = duel(tank, &foot);
            // A short unloading window rewards fast damage. A glass
            // cannon that loses too much in a stand-up fight cannot hold.
            if alt <= 0
                || alt * 5 < exchange(ordinary) * 4
                || volley(duel(s, &foot)) < 2 * volley(ordinary)
            {
                return None;
            }
            worst = Some(worst.map_or(alt, |v: i64| v.min(alt)));
        }
        Some((worst?, code))
    };
    crate::knowledge::ANTI_AIR_CODES
        .iter()
        .copied()
        .filter_map(score)
        .max()
        .map(|(_, code)| code)
}

fn first(t: &Turn, market: &Investment, screen: &str) -> bool {
    market.active > 0
        && !market.selling
        && market.recovering().is_none()
        && !t.policy.maritime()
        && t.w.count(&[screen]) == 0
}

/// The first mandatory bid on a line wins ties. An extra worker can hold
/// that line past the arrival of a visible infantry wave. Prefer the first
/// screen only for that race. Leave the worker in the auction, with both
/// prices, admission checks and higher priorities unchanged.
pub(super) fn break_tie(
    t: &Turn,
    market: &Investment,
    production: &crate::production::Production,
    bids: &mut [Request],
    priority: u8,
    screen: &str,
) {
    let w = t.w;
    if !first(t, market, screen)
        || production.requested(screen)
        || list(w.view, "production")
            .iter()
            .any(|q| q["category"] == "vehicle")
    {
        return;
    }
    let Some(next) = bids
        .iter()
        .position(|b| b.priority == priority && b.code == screen)
    else {
        return;
    };
    let Some(first) = bids[..next]
        .iter()
        .position(|b| b.priority == priority && t.book.has_role(&b.code, Role::Miner))
    else {
        return;
    };
    let worker = &bids[first].code;
    let Some((cost, income_cost)) = production
        .quote(t, screen, "vehicle")
        .zip(production.quote(t, worker, "vehicle"))
    else {
        return;
    };
    if cost <= 0
        || cost >= income_cost
        || w.cash.is_none_or(|cash| cash < cost)
        || production.requested(worker)
    {
        return;
    }
    let Some((build, delay)) = production
        .ready_in(t, screen, "vehicle")
        .zip(production.ready_in(t, worker, "vehicle"))
    else {
        return;
    };
    if approaches(t, build.saturating_add(delay)) {
        bids[first..=next].rotate_right(1);
    }
}

/// Recheck the same race for a first screen already under construction.
/// The production clock refuses paused, stale or mismatched heads. A
/// fresh worker cannot use ready_in while this vehicle owns the line.
pub(super) fn keep_building(
    t: &Turn,
    market: &Investment,
    p: &crate::production::Production,
    code: &str,
    cash: i32,
) -> bool {
    let w = t.w;
    if !first(t, market, code)
        || market.field_staging()
        || w.surplus.is_none_or(|v| v < 0)
        || count_kind(w, t.book, Kind::Refinery) == 0
    {
        return false;
    }
    let Some((left, due)) = p
        .ready_in(t, code, "vehicle")
        .zip(p.balance_due("vehicle", code))
    else {
        return false;
    };
    if left == 0
        || due <= 0
        || cash
            .saturating_sub(market.capital())
            .saturating_sub(schedule::repair_reserve(t))
            < due
    {
        return false;
    }
    let Some(cost) = p.quote(t, code, "vehicle") else {
        return false;
    };
    let delay = w
        .offers
        .iter()
        .filter(|a| a["kind"] == "produce" && a["category"] == "vehicle")
        .map(|a| text(a, "type"))
        .filter(|worker| {
            t.book.has_role(worker, Role::Miner)
                && p.quote(t, worker, "vehicle").is_some_and(|v| v > cost)
        })
        .map(|worker| p.period(t, worker, "vehicle", 0))
        .filter(|&period| period > 0)
        .min();
    delay.is_some_and(|period| approaches(t, left.saturating_add(54 * period)))
}

fn approaches(t: &Turn, deadline: u32) -> bool {
    let w = t.w;
    let Some((owner, _)) = t.intel.knowledge.primary_entry() else {
        return false;
    };
    let quick = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && e.object.category == "infantry"
                && text(e.object.raw, "owner") == owner
                && e.object.hp != Some(0)
                && !e.stats.air
                && !e.stats.aircraft
                && e.stats.speed > 0
                && e.stats.guns(false).next().is_some()
                && w.bases.iter().take(16).any(|b| {
                    b.hp != Some(0)
                        && crate::operations::contact_time(e.center(), b.pos, &e.stats) as u32
                            <= deadline
                        && t.intel.directive.operation.land_link(b.pos, e.center()) != Some(false)
                })
        })
        .take(CROWD)
        .count();
    quick == CROWD
}

#[cfg(test)]
mod purchase;

#[cfg(test)]
mod tests {
    use super::*;

    /// Stock numbers against a 125-point soldier with 15 damage per 25 frames.
    const FLAK: Duel = Duel {
        rate: 1250,
        splash: 256,
        body: 180,
        taken: 150,
        price: 500,
    };
    const CANNON: Duel = Duel {
        rate: 340,
        splash: 77,
        body: 400,
        taken: 150,
        price: 900,
    };

    #[test]
    fn a_blast_weapon_beats_a_cannon_against_soldiers() {
        assert!(exchange(FLAK) * 10 > exchange(CANNON) * 13);
        // Without the blast and with a slow gun the advantage is gone.
        let dud = Duel {
            rate: 300,
            splash: 0,
            ..FLAK
        };
        assert!(exchange(dud) < exchange(FLAK) / 2);
    }

    #[test]
    fn unarmed_or_unpriced_vehicles_have_no_value() {
        assert_eq!(exchange(Duel { rate: 0, ..FLAK }), 0);
        assert_eq!(exchange(Duel { price: 0, ..FLAK }), 0);
        assert!(exchange(Duel { taken: 0, ..FLAK }) > 0);
    }

    #[test]
    fn only_a_real_crowd_changes_the_line() {
        assert_eq!(quota(9, 100, 900), 0);
        assert_eq!(quota(10, 100, 1_000), 2);
        assert_eq!(quota(42, 100, 4_200), 7);
        assert_eq!(quota(200, 100, 20_000), 8);
        // Twelve soldiers next to eight tanks are an escort.
        assert_eq!(quota(12, 100, 8_400), 0);
    }
}
