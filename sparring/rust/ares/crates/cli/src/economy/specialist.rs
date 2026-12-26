//! The national answer to a crowd of soldiers. Iraq has desolators, Britain
//! has snipers and Yuri has virus gunners. All of them need a radar, which the
//! usual build order puts up long after the crowd has arrived. A seen crowd
//! therefore moves the radar and the first specialists ahead of further guns,
//! and their price is set aside until they stand.
use super::*;
use crate::{campaign::Country, production::Production};

/// Fewer soldiers are an escort that guns can deal with.
const CROWD: usize = 14;
/// Basic soldiers kept as the first line while the specialists are paid.
const PICKETS: usize = 11;
/// Enemies this close to the yard are on their way to it.
const ALERT: i32 = 34;

/// Specialist and the number of soldiers one of them answers for.
fn choice(country: Country) -> Option<(&'static str, usize)> {
    match country {
        Country::Iraq => Some(("DESO", 18)),
        Country::Britain => Some(("SNIPE", 12)),
        Country::Yuri => Some(("VIRUS", 12)),
        _ => None,
    }
}

pub(super) fn is_choice(t: &Turn, code: &str) -> bool {
    choice(t.intel.directive.country).is_some_and(|x| x.0 == code)
}

/// `insured` is a bet on what no scout has seen. A crowd in the fog arrives
/// before the radar does, and one specialist is cheap against forty soldiers.
fn wanted(crowd: usize, each: usize, insured: bool) -> usize {
    if crowd < CROWD {
        return usize::from(insured);
    }
    crowd.div_ceil(each.max(1)).clamp(2, 3)
}

/// The first specialist stops the crowd. With nobody around, the second
/// refinery earns the price of the others.
fn patient(own: usize, near: usize, docks: usize) -> bool {
    own > 0 && near < CROWD / 2 && docks < 2
}

#[derive(Clone, Copy, Debug)]
struct Need {
    unit: &'static str,
    radar: bool,
    missing: usize,
}

/// The rival's army is still unknown, or it does not rely on armor.
fn insured(t: &Turn) -> bool {
    t.policy.knobs.on("specialist-insurance")
        && t.intel
            .knowledge
            .primary()
            .is_none_or(|p| p.grounds <= p.crowd + 2)
}

fn need(t: &Turn) -> Option<Need> {
    if !t.policy.knobs.on("crowd-specialist") {
        return None;
    }
    let (unit, each) = choice(t.intel.directive.country)?;
    let count = |kind| t.w.count(&kind_codes(t.book, kind));
    if count(Kind::Refinery) == 0 || count(Kind::Barracks) == 0 {
        return None;
    }
    let foot = crowd(t);
    let near = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.category == "infantry")
        .filter(|e| e.center().d(t.w.home) <= ALERT * ALERT)
        .count();
    let own = t.w.count(&[unit]);
    let missing = if patient(own, near, count(Kind::Refinery)) {
        0
    } else {
        wanted(foot, each, insured(t)).saturating_sub(own)
    };
    (missing > 0).then_some(Need {
        unit,
        radar: count(Kind::Radar) == 0,
        missing,
    })
}

/// Soldiers of the rival in the current memory.
fn crowd(t: &Turn) -> usize {
    t.intel.knowledge.primary().map_or(0, |p| p.crowd)
}

fn price(t: &Turn, code: &str, category: &str, usual: i32) -> i32 {
    let s = t.book.get(code, category, 0, None);
    if s.cost_known && s.price > 0 {
        s.price
    } else {
        usual
    }
}

/// The specialists replace most guns, so the income comes next.
fn owed_depot(t: &Turn) -> bool {
    let depots = kind_codes(t.book, Kind::Refinery);
    t.policy.knobs.on("crowd-specialist")
        && choice(t.intel.directive.country).is_some()
        && wanted(crowd(t), 1, insured(t)) > 0
        && t.w.count(&depots) == 1
        && !list(t.w.view, "production")
            .iter()
            .any(|q| depots.contains(&text(q, "type")))
}

/// What an item still costs. The engine charges a build step by step, and a
/// paused one waits for exactly this money.
pub(super) fn rest(price: i32, progress: Option<i32>) -> i32 {
    let done = progress.map_or(0, |v| v.clamp(0, 100));
    price * (100 - done) / 100
}

/// Whether the first war factory waits for the first specialist. A crowd that
/// left early arrives before the first tank pays off, and one specialist holds
/// it at half the price of a factory.
pub(super) fn first(t: &Turn) -> bool {
    t.policy.knobs.on("specialist-first")
        && (insured(t) || crowd(t) >= CROWD)
        && need(t).is_some()
        && t.w
            .count(&[choice(t.intel.directive.country).map_or("", |x| x.0)])
            == 0
}

/// Credits that no gun and no further basic soldier may take.
pub(crate) fn reserve(t: &Turn) -> i32 {
    if !t.policy.knobs.on("crowd-specialist") || choice(t.intel.directive.country).is_none() {
        return 0;
    }
    let started = |codes: &[&str]| {
        list(t.w.view, "production")
            .iter()
            .find(|q| codes.contains(&text(q, "type")))
            .map(|q| num(q, "progress").unwrap_or(0))
    };
    let depots = kind_codes(t.book, Kind::Refinery);
    let depot = match started(&depots) {
        Some(p) if t.w.count(&depots) < 2 && (crowd(t) > 0 || insured(t)) => rest(2_000, Some(p)),
        None if owed_depot(t) => 2_000,
        _ => 0,
    };
    let Some(n) = need(t) else { return depot };
    let tower = if n.radar {
        rest(1_000, started(&kind_codes(t.book, Kind::Radar)))
    } else {
        0
    };
    let one = price(t, n.unit, "infantry", 600);
    let begun = started(&[n.unit]);
    let open = n
        .missing
        .saturating_sub(usize::from(begun.is_some()))
        .min(1);
    depot + tower + one * open as i32 + begun.map_or(0, |p| rest(one, Some(p)))
}

/// Whether a purchase waits for the specialists and the second refinery.
pub(crate) fn waits(t: &Turn, cost: i32) -> bool {
    let hold = reserve(t);
    hold > 0 && t.w.cash.unwrap_or(0) < hold + cost
}

/// Basic soldiers wait only once a first line of them stands.
pub(super) fn enough_pickets(t: &Turn) -> bool {
    t.w.count(crate::knowledge::BASIC_INFANTRY_CODES) + crate::shelters::crew(t) >= PICKETS
}

pub(super) fn request(t: &Turn, p: &Production) -> Option<(u8, String)> {
    // Without a crowd in sight the income comes first.
    let calm = crowd(t) < CROWD && owed_depot(t);
    let n = need(t).filter(|_| !calm);
    let offered = |code: &str| {
        t.w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && text(a, "type") == code)
    };
    if let Some(n) = n
        && offered(n.unit)
        && !p.requested(n.unit)
    {
        return Some((240, n.unit.to_owned()));
    }
    let radar = kind_codes(t.book, Kind::Radar);
    if n.is_none() || n.is_some_and(|n| !n.radar) {
        // Work on the depot starts with whatever is there.
        return kind_codes(t.book, Kind::Refinery)
            .iter()
            .filter(|_| owed_depot(t) && t.w.cash.unwrap_or(0) >= 700)
            .find(|c| offered(c) && !p.requested(c))
            .map(|c| (239, (*c).to_owned()));
    }
    if n.is_some_and(|n| n.radar)
        && !radar.iter().any(|c| p.requested(c))
        && let Some(code) = radar.iter().find(|c| offered(c))
    {
        return Some((240, (*code).to_owned()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crowd_calls_for_specialists() {
        assert_eq!(wanted(13, 18, false), 0);
        assert_eq!(wanted(0, 18, true), 1, "a crowd may hide in the fog");
        assert_eq!(wanted(14, 18, false), 2);
        assert_eq!(wanted(50, 18, true), 3);
        assert_eq!(
            wanted(200, 12, false),
            3,
            "the rest of the army still matters"
        );
    }

    #[test]
    fn a_started_build_keeps_the_claim_on_its_rest() {
        assert_eq!(rest(2_000, None), 2_000);
        assert_eq!(rest(2_000, Some(40)), 1_200);
        assert_eq!(rest(2_000, Some(100)), 0);
        assert_eq!(rest(2_000, Some(-5)), 2_000);
    }

    #[test]
    fn the_second_one_waits_for_the_second_refinery() {
        assert!(patient(1, 0, 1));
        assert!(!patient(0, 0, 1), "one is always needed");
        assert!(!patient(1, 20, 1), "the crowd is here");
        assert!(!patient(1, 0, 2));
    }

    #[test]
    fn nations_without_a_specialist_keep_their_usual_order() {
        assert_eq!(choice(Country::Iraq).map(|x| x.0), Some("DESO"));
        assert_eq!(choice(Country::Britain).map(|x| x.0), Some("SNIPE"));
        for c in [Country::America, Country::Russia, Country::Unknown] {
            assert!(choice(c).is_none(), "{c:?}");
        }
    }
}
