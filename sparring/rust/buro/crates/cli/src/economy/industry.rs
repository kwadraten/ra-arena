//! An early income floor. The marginal model in `investment/growth.rs` needs a
//! cash surplus, but a tank line spends every credit first. Until the floor is
//! reached, workers and refineries therefore outrank further tanks. A rush
//! belief or an enemy at the gates hands the money back to the army.
use super::*;
use crate::{investment::Investment, params::P, production::Production};

/// Public state the floor depends on.
#[derive(Clone, Copy, Debug)]
struct Plant {
    workers: usize,
    docks: usize,
    factories: usize,
    /// Workers one refinery unloads without a queue.
    per: usize,
    /// Known deposits within reach, in credits.
    stock: i64,
}

/// (needs a worker, needs a refinery)
fn shortage(p: Plant, workers: i32, docks: i32, price: i32) -> (bool, bool) {
    let (workers, docks) = (workers.max(0) as usize, docks.max(0) as usize);
    if p.factories == 0 || p.docks == 0 || p.per == 0 {
        return (false, false);
    }
    // Every worker has to earn its price back from deposits already seen.
    let paid = p.stock >= (p.workers as i64 + 1) * i64::from(price.max(0)) * 2;
    let worker = paid && p.workers < workers && p.workers < p.docks * p.per;
    let dock =
        p.docks < docks && paid && (p.docks == 1 || p.workers >= workers.min(p.docks * p.per));
    (worker, dock)
}

/// Whether the army has the first claim on every credit. A label from the
/// opening says little about the balance an hour later, and a rival with
/// tanks is as urgent as one with a crowd, so the odds at home decide.
pub(super) fn pressed(t: &Turn) -> bool {
    if t.policy.knobs.on("industry-odds") {
        crate::operations::home_odds(t).is_some_and(urgent)
    } else {
        crate::campaign::rushing(t)
    }
}

/// Enemies this close interrupt the work at home.
const NEAR: i32 = 28;
/// Fewer fighters than this are stragglers of the last wave.
const WAVE: usize = 6;
/// Workers that pay for themselves between two waves of any rush.
const FLOOR: usize = 4;

/// Workers beyond the floor that a long game pays for.
fn seasons(frame: u32) -> i32 {
    (frame.saturating_sub(6_000) / 3_000).min(4) as i32
}

/// A larger economy while scouting shows little military investment.
const CREW: i32 = 6;

/// Between two waves nobody stands at the gates. A rush sends its next body
/// from its own barracks, and a worker bought now has earned its price back
/// before the wave after that.
pub(super) fn lull(t: &Turn) -> bool {
    t.policy.knobs.on("lull-growth") && calm(t)
}

/// A defended interval after a real visit can pay for a missing factory.
/// A style estimate is neither proof of a past visit nor of renewed contact.
pub(super) fn rearm(t: &Turn, m: &Investment, report: &Assessment) -> bool {
    m.raids.count > 0
        && !m.raids.contact
        && m.active > 0
        && !m.selling
        && m.recovering().is_none()
        && !t.policy.maritime()
        && !t.map.atlas.oil_only
        && !t.intel.directive.trade.active()
        && t.policy.knobs.on("industry")
        && t.w.surplus.is_some_and(|p| p >= 0)
        && count_kind(t.w, t.book, Kind::Refinery) > 0
        && count_kind(t.w, t.book, Kind::Factory) == 0
        && report.pickets(t).established()
        && lull(t)
}

/// Whether no body of enemies stands near the base.
pub(super) fn calm(t: &Turn) -> bool {
    quiet(
        t.intel
            .targets
            .iter()
            .filter(|e| e.enemy && !e.stats.building && !e.miner && e.danger > 0)
            .map(|e| e.center().d(t.w.home)),
    )
}

fn quiet(ways: impl Iterator<Item = i32>) -> bool {
    ways.filter(|&d| d <= NEAR * NEAR).count() < WAVE
}

fn urgent(odds: u32) -> bool {
    odds < 6_000
}

/// Credits of living fighters that have to stand behind each step beyond the
/// first pair of workers and docks. Growth without them feeds the rival.
const ESCORT: i64 = 900;

/// How far growth may go with that army: (workers, docks).
fn covered(army: i64, workers: i32, docks: i32) -> (i32, i32) {
    let steps = i32::try_from(army.max(0) / ESCORT).unwrap_or(i32::MAX / 2);
    // The third dock costs as much as two tanks and unloads two more workers.
    let extra = (steps - 3).max(0) / 2;
    (
        workers.min(steps.saturating_add(2)),
        docks.min(extra.saturating_add(2)),
    )
}

/// Living value of everything that fights in the field.
pub(crate) fn army(t: &Turn) -> i64 {
    t.w.units
        .iter()
        .filter(|u| u.category != "building")
        .map(|u| (u, t.book.profile(*u)))
        .filter(|(_, s)| s.primary.base > 0 && !s.air)
        .map(|(u, s)| i64::from(s.price.max(0)) * i64::from(u.hp.unwrap_or(100)) / 100)
        .sum()
}

/// Live capacity. A proposal can account for queued additions, but funding
/// the worker already on the line must only count workers that can unload.
fn plant(t: &Turn, m: &Investment) -> Option<(usize, Plant)> {
    if !t.policy.knobs.on("industry")
        || m.selling
        || m.destination.is_some()
        || t.w.surplus.is_none_or(|q| q < 0)
    {
        return None;
    }
    // Slave miners follow their own capacity model.
    let i = (0..2).find(|&i| t.w.count(&[FACTORY[i]]) > 0 && t.w.count(&[REFINERY[i]]) > 0)?;
    let plant = Plant {
        workers: m.active,
        docks: t.w.count(&[REFINERY[i]]),
        factories: 1,
        per: t.book.harvesters_per_refinery[i],
        stock: m.controlled_ore.unwrap_or_else(|| {
            t.map.atlas.fields.iter().fold(0_i64, |sum, f| {
                let (ore, gems) = crate::investment::volume(&t.map.atlas, *f);
                sum + ore * i64::from(t.book.ore) + gems * i64::from(t.book.gems)
            })
        }),
    };
    Some((i, plant))
}

/// Can a second worker use today's dock and recover its price? This same
/// check governs the bid and its place in the spending order.
pub(super) fn supports_pair(t: &Turn, m: &Investment, code: &str) -> bool {
    let Some((i, plant)) = plant(t, m) else {
        return false;
    };
    let price = t.book.get(code, "vehicle", 0, None).price;
    MINER[i] == code && price > 0 && shortage(plant, 2, 0, price).0
}

pub(super) fn requests(t: &Turn, m: &Investment, p: &Production) -> Vec<(u8, String)> {
    bids(t, m, p, None)
}

/// Selling an idle dock doesn't help if the same income floor would
/// immediately buy it back. Recompute the bid with one fewer such dock.
pub(super) fn would_replace(t: &Turn, m: &Investment, p: &Production, code: &str) -> bool {
    bids(t, m, p, Some(code)).iter().any(|(_, c)| c == code)
}

fn bids(t: &Turn, m: &Investment, p: &Production, retired: Option<&str>) -> Vec<(u8, String)> {
    let Some((i, mut plant)) = plant(t, m) else {
        return Vec::new();
    };
    let knobs = &t.policy.knobs;
    let danger = m.imminent || pressed(t);
    if danger && !lull(t) {
        return Vec::new();
    }
    let (worker, depot) = (MINER[i], REFINERY[i]);
    if retired == Some(depot) {
        plant.docks = plant.docks.saturating_sub(1);
    }
    plant.workers += usize::from(p.requested(worker));
    plant.docks += usize::from(p.requested(depot));
    let price = p.quote(t, worker, "vehicle").unwrap_or(1400);
    let mut goal = (
        knobs.get(P::EconomyIndustryMiners),
        knobs.get(P::EconomyIndustryRefineries),
    );
    if knobs.on("growth-parity") {
        goal = covered(army(t), goal.0, goal.1);
    }
    if danger {
        // Only the floor, and no third refinery. Both rise with the hours: a
        // rival with the larger income never lets the odds become even, and
        // four workers would then have to do for the whole game.
        let late = if knobs.on("long-floor") {
            seasons(t.w.frame)
        } else {
            0
        };
        goal = (
            goal.0.min(FLOOR as i32 + late),
            goal.1.min(2 + (late + 1) / 2),
        );
    } else if lull(t) {
        goal.0 = goal.0.max(FLOOR as i32);
    }
    if knobs.on("engine-workers")
        && engine::growth(t)
        && calm(t)
        && (!engine::adaptive(t) || !danger)
    {
        goal = (goal.0.max(CREW), goal.1.max(3));
    }
    let (short, dock) = shortage(plant, goal.0, goal.1, price);
    let mut out = Vec::new();
    if short {
        out.push((236, worker.to_owned()));
    }
    // Without a survey, retain the existing second-dock insurance.
    // A measured zero is evidence against it, even in a rich treasury.
    let unsurveyed = m.controlled_ore.is_none() && t.map.atlas.fields.is_empty();
    if dock || unsurveyed && plant.docks == 1 && goal.1 >= 2 && plant.per > 0 {
        out.push((236, depot.to_owned()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Plant = Plant {
        workers: 1,
        docks: 1,
        factories: 1,
        per: 2,
        stock: 60_000,
    };

    #[test]
    fn stragglers_do_not_stop_the_work_and_a_wave_does() {
        assert!(quiet([].into_iter()));
        assert!(quiet([100, 100, 100, 100, 100].into_iter()));
        assert!(!quiet([100; 6].into_iter()));
        assert!(quiet([40 * 40; 50].into_iter()), "still on the way");
    }

    #[test]
    fn a_factory_grows_workers_first_and_docks_in_step() {
        assert_eq!(shortage(BASE, 4, 3, 1400), (true, true));
        let two = Plant {
            workers: 2,
            docks: 2,
            ..BASE
        };
        assert_eq!(shortage(two, 4, 3, 1400), (true, false));
        let full = Plant {
            workers: 4,
            docks: 2,
            ..BASE
        };
        assert_eq!(shortage(full, 4, 3, 1400), (false, true));
        let done = Plant {
            workers: 4,
            docks: 3,
            ..BASE
        };
        assert_eq!(shortage(done, 4, 3, 1400), (false, false));
    }

    #[test]
    fn growth_waits_for_the_tanks_that_cover_it() {
        assert_eq!(covered(0, 4, 3), (2, 2), "the first pair is free");
        assert_eq!(covered(1_800, 4, 3), (4, 2));
        assert_eq!(covered(4_499, 4, 3), (4, 2));
        assert_eq!(covered(4_500, 4, 3), (4, 3));
        assert_eq!(covered(90_000, 4, 3), (4, 3), "the floor stays the limit");
        assert_eq!(covered(-5, 1, 1), (1, 1));
    }

    #[test]
    fn an_even_fight_at_home_comes_before_growth() {
        assert!(urgent(500) && urgent(5_000));
        assert!(!urgent(9_500));
    }

    #[test]
    fn nothing_is_requested_before_the_first_production_line() {
        for p in [
            Plant {
                factories: 0,
                ..BASE
            },
            Plant { docks: 0, ..BASE },
            Plant { per: 0, ..BASE },
        ] {
            assert_eq!(shortage(p, 4, 3, 1400), (false, false), "{p:?}");
        }
    }

    #[test]
    fn a_long_siege_still_raises_the_floor() {
        assert_eq!(seasons(5_000), 0, "the first crowds decide the opening");
        assert_eq!(seasons(9_000), 1);
        assert_eq!(seasons(18_000), 4);
        assert_eq!(seasons(90_000), 4);
    }

    #[test]
    fn a_poor_neighborhood_does_not_attract_more_workers() {
        let poor = Plant {
            stock: 5_000,
            workers: 2,
            docks: 2,
            ..BASE
        };
        assert_eq!(shortage(poor, 4, 3, 1400), (false, false));
    }

    #[test]
    fn plot_even_the_second_dock_needs_recoverable_stock() {
        for (stock, dock) in [(0, false), (1399, false), (5600, true), (60000, true)] {
            assert_eq!(
                shortage(Plant { stock, ..BASE }, 4, 3, 1400).1,
                dock,
                "stock={stock}"
            );
        }
    }

    #[test]
    fn a_zero_floor_switches_the_rule_off() {
        assert_eq!(shortage(BASE, 0, 0, 1400), (false, false));
    }
}
