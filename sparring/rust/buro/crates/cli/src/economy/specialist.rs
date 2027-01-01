//! The national answer to a crowd of soldiers. Iraq has desolators, the
//! Allies have navy commandos, Cuba and Libya have living bombs and Yuri has
//! virus gunners. All of them need a radar, which the
//! usual build order puts up long after the crowd has arrived. A seen crowd
//! therefore moves the radar and the first specialists ahead of further guns,
//! and their price is set aside until they stand.
use super::*;
use crate::{campaign::Country, production::Production};
use buro_strategy::style::{Style, StyleBelief};

/// Fewer soldiers are an escort that guns can deal with.
const CROWD: usize = 14;
/// Basic soldiers kept as the first line while the specialists are paid.
const PICKETS: usize = 11;
/// Enemies this close to the yard are on their way to it.
const ALERT: i32 = 34;

/// The national answer to a crowd.
#[derive(Clone, Copy, Debug)]
struct Answer {
    unit: &'static str,
    category: &'static str,
    /// Soldiers that one of them answers for.
    each: usize,
    /// More of them leave the tanks without money.
    most: usize,
    /// Cheap enough to stand ready before anybody has seen a crowd.
    early: bool,
    /// Needs a radar.
    tower: bool,
}

fn choice(country: Country) -> Option<Answer> {
    let foot = |unit, each, most| Answer {
        unit,
        category: "infantry",
        each,
        most,
        early: true,
        tower: true,
    };
    match country {
        Country::Iraq => Some(foot("DESO", 18, 3)),
        // One shot per soldier, six shots a second and two cells more range.
        Country::America
        | Country::Korea
        | Country::France
        | Country::Germany
        | Country::Britain => Some(foot("GHOST", 16, 3)),
        Country::Cuba => Some(foot("TERROR", 8, 6)),
        Country::Libya => Some(Answer {
            unit: "DTRUCK",
            category: "vehicle",
            each: 40,
            most: 2,
            early: false,
            tower: true,
        }),
        // Heavy armor leaves a quarter of a rifle bullet, and the flak hits
        // everybody in the cell. No radar needed.
        Country::Russia => Some(Answer {
            unit: "HTK",
            category: "vehicle",
            each: 14,
            most: 4,
            early: false,
            tower: false,
        }),
        Country::Yuri => Some(foot("VIRUS", 12, 3)),
        _ => None,
    }
}

pub(super) fn is_choice(t: &Turn, code: &str) -> bool {
    choice(t.intel.directive.country).is_some_and(|x| x.unit == code)
}

pub(super) fn first_answer(t: &Turn, code: &str) -> bool {
    is_choice(t, code)
        && t.w.count(&[code]) == 0
        && riding(t, code) == 0
        && need(t).is_some_and(|n| !n.radar)
}

/// `insured` is a bet on what no scout has seen. A crowd in the fog arrives
/// before the radar does, and one specialist is cheap against forty soldiers.
fn wanted(crowd: usize, answer: Answer, insured: bool) -> usize {
    if crowd < CROWD {
        return usize::from(insured && answer.early);
    }
    let least = 2.min(answer.most);
    crowd.div_ceil(answer.each.max(1)).clamp(least, answer.most)
}

/// The first specialist stops the crowd. With nobody around, the second
/// refinery earns the price of the others.
fn patient(own: usize, near: usize, docks: usize) -> bool {
    own > 0 && near < CROWD / 2 && docks < 2
}

#[derive(Clone, Copy, Debug)]
struct Need {
    unit: &'static str,
    category: &'static str,
    radar: bool,
    missing: usize,
}

/// Below this chance of a rush, in basis points, the first tank is worth more
/// than a specialist. A rival nobody has looked at stays above it.
const LIKELY: i32 = 800;

/// Whether a rush is likely enough to pay for its answer in advance.
fn worthwhile(style: Option<&StyleBelief>) -> bool {
    style.is_none_or(|s| s.odds(Style::Flood) >= LIKELY)
}

/// Workers that the line has to build before it stands on its own.
const CREW: usize = 3;

/// Whether the bet can wait for the line. A rival whose seat the scouts have
/// not found lives far away. His crowd needs until the first tank as well, and
/// radar, power and specialist cost more than the factory that builds it.
fn remote(unsettled: bool, crowd: usize, factories: usize, workers: usize) -> bool {
    unsettled && crowd == 0 && (factories == 0 || workers < CREW)
}

/// The rival's army is still unknown, or it does not rely on armor.
fn insured(t: &Turn) -> bool {
    t.policy.knobs.on("specialist-insurance")
        && !(t.policy.knobs.on("line-first")
            && remote(
                t.map.atlas.unsettled,
                crowd(t),
                t.w.count(&kind_codes(t.book, Kind::Factory)),
                t.w.count(MINER),
            ))
        && match response(t) {
            Reply::AntiFoot | Reply::Hold { infantry: true } => true,
            // Only withdraw the speculative specialist. The observed crowd
            // and the guaranteed pickets still use their ordinary thresholds.
            Reply::AntiArmor | Reply::Grow | Reply::Probe => false,
            Reply::Hold { infantry: false } | Reply::Unknown => t
                .intel
                .knowledge
                .primary()
                .is_none_or(|p| p.grounds <= p.crowd + 2 && worthwhile(p.style.as_ref())),
        }
}

fn need(t: &Turn) -> Option<Need> {
    if !t.policy.knobs.on("crowd-specialist") {
        return None;
    }
    let answer = choice(t.intel.directive.country)?;
    let unit = answer.unit;
    let count = |kind| t.w.count(&kind_codes(t.book, kind));
    if count(Kind::Refinery) == 0 || count(Kind::Barracks) == 0 {
        return None;
    }
    // The usual order brings the factory soon enough.
    if answer.category == "vehicle" && count(Kind::Factory) == 0 {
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
    let own = t.w.count(&[unit]) + riding(t, unit);
    let missing = if patient(own, near, count(Kind::Refinery)) {
        0
    } else {
        wanted(foot, answer, insured(t)).saturating_sub(own)
    };
    (missing > 0).then_some(Need {
        unit,
        category: answer.category,
        radar: answer.tower && count(Kind::Radar) == 0,
        missing,
    })
}

/// Whether the radar is a step to a specialist that is needed now. Paused
/// behind a stream of tanks it blocks the yard, and no refinery can start.
pub(super) fn blind(t: &Turn) -> bool {
    need(t).is_some_and(|n| n.radar)
}

/// Commandos inside an infantry fighting vehicle are not listed as soldiers.
fn riding(t: &Turn, unit: &str) -> usize {
    if !crate::knowledge::contains_code(crate::knowledge::CodeSet::Marksman, unit) {
        return 0;
    }
    t.w.units
        .iter()
        .filter(|u| crate::knowledge::IFV_CODES.contains(&u.code) && t.w.loaded(**u))
        .count()
}

/// A commando in an infantry fighting vehicle shoots as fast, one cell farther
/// and from behind armor that leaves half of every bullet. One empty car at a
/// time, and only for a commando who has none.
fn car(t: &Turn, p: &Production) -> Option<&'static str> {
    if !t.policy.knobs.on("commando-ride") || crowd(t) < CROWD {
        return None;
    }
    let answer = choice(t.intel.directive.country)?;
    let code = crate::knowledge::IFV_CODES[0];
    let empty =
        t.w.units
            .iter()
            .filter(|u| u.code == code && !t.w.loaded(**u))
            .count();
    let rider = crate::knowledge::contains_code(crate::knowledge::CodeSet::Marksman, answer.unit);
    let offered =
        t.w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && text(a, "type") == code);
    (rider
        && empty == 0
        && riding(t, answer.unit) < 2
        && t.w.count(&[answer.unit]) > 0
        && offered
        && !p.requested(code))
    .then_some(code)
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
    !t.map.atlas.oil_only
        && t.policy.knobs.on("crowd-specialist")
        && choice(t.intel.directive.country).is_some()
        && (crowd(t) >= CROWD || insured(t))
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
            .count(&[choice(t.intel.directive.country).map_or("", |x| x.unit)])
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
    let one = price(t, n.unit, n.category, 600);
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
        if let Some(code) = car(t, p) {
            return Some((236, code.to_owned()));
        }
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
    fn the_bet_on_a_far_crowd_waits_for_the_line() {
        assert!(remote(true, 0, 0, 1));
        assert!(remote(true, 0, 1, CREW - 1));
        assert!(!remote(true, 0, 1, CREW), "the line stands");
        assert!(!remote(false, 0, 0, 1), "the rival is near enough to see");
        assert!(!remote(true, 5, 0, 1), "his crowd is on its way");
    }

    #[test]
    fn a_rival_without_a_crowd_at_home_needs_no_insurance() {
        use buro_strategy::style::Sighting;
        let watch = |foot, inspected| {
            let mut b = StyleBelief::default();
            for frame in (1_536..3_300).step_by(256) {
                b.update(&Sighting {
                    frame,
                    foot,
                    inspected,
                    mustered: true,
                    ..Default::default()
                });
            }
            b
        };
        assert!(worthwhile(None), "nothing is known");
        assert!(worthwhile(Some(&watch(0, false))), "nobody has been there");
        assert!(!worthwhile(Some(&watch(3, true))), "a patrol at home");
        assert!(worthwhile(Some(&watch(30, true))), "a crowd at home");
    }

    #[test]
    fn only_a_crowd_calls_for_specialists() {
        let deso = choice(Country::Iraq).unwrap();
        assert_eq!(wanted(13, deso, false), 0);
        assert_eq!(wanted(0, deso, true), 1, "a crowd may hide in the fog");
        assert_eq!(wanted(14, deso, false), 2);
        assert_eq!(wanted(50, deso, true), 3);
        assert_eq!(
            wanted(200, deso, false),
            3,
            "the rest of the army still matters"
        );
    }

    #[test]
    fn cheap_bombs_come_in_numbers_and_trucks_only_on_evidence() {
        let cuba = choice(Country::Cuba).unwrap();
        assert_eq!(wanted(40, cuba, false), 5);
        let libya = choice(Country::Libya).unwrap();
        assert_eq!(wanted(0, libya, true), 0, "a truck is no insurance");
        assert_eq!(wanted(45, libya, true), 2);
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
        assert_eq!(choice(Country::Iraq).map(|x| x.unit), Some("DESO"));
        assert_eq!(choice(Country::Britain).map(|x| x.unit), Some("GHOST"));
        assert!(!choice(Country::Russia).unwrap().tower);
        assert!(choice(Country::Unknown).is_none());
    }
}
