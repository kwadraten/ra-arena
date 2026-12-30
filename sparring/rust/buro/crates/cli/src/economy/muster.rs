//! Turns idle money into basic infantry. The infantry lane is separate from
//! the building and vehicle lanes, so soldiers only cost cash. The capital the
//! opening still needs is set aside first, hence no structure or tank waits.
use super::*;
use crate::{
    investment::Investment, knowledge::BASIC_INFANTRY_CODES, params::P, production::Production,
};

const HORIZON: u32 = 384;

/// Structures the opening cannot do without, with the desired number of each.
const OPENING: [(Kind, usize); 4] = [
    (Kind::Power, 1),
    (Kind::Refinery, 2),
    (Kind::Factory, 1),
    (Kind::Radar, 1),
];

/// Price of the still missing opening structures that are on offer. An item in
/// production is already charged by the forecast.
fn commitments(t: &Turn, p: &Production) -> i32 {
    let mut sum = 0_i32;
    for (kind, wanted) in OPENING {
        let codes = kind_codes(t.book, kind);
        let wanted = if kind == Kind::Refinery && t.map.atlas.oil_only {
            usize::from(!parked_proc(t))
        } else {
            wanted
        };
        let missing = wanted.saturating_sub(t.w.count(&codes));
        if missing == 0 || codes.iter().any(|c| p.requested(c)) {
            continue;
        }
        let price = codes
            .iter()
            .filter(|c| t.w.offers.iter().any(|a| text(a, "type") == **c))
            .filter_map(|c| p.quote(t, c, "building"))
            .min()
            // A prerequisite is still missing, so assume the usual price.
            .unwrap_or(match kind {
                Kind::Refinery | Kind::Factory => 2000,
                Kind::Radar => 1000,
                _ => 0,
            });
        sum = sum.saturating_add(price.saturating_mul(missing as i32));
    }
    sum
}

/// The infantry count worth keeping. A seen infantry crowd raises the cap, as
/// equal numbers are what the square law asks for behind static defenses.
/// Under a rush belief the unseen part of the crowd is assumed as well.
fn quota(cap: i32, enemy_foot: usize, rush: bool) -> usize {
    let cap = cap.max(0) as usize;
    if cap == 0 {
        return 0;
    }
    if rush {
        return (cap * 2).max((enemy_foot + enemy_foot / 4).min(cap * 3));
    }
    cap.max(enemy_foot.min(cap * 2))
}

pub(super) fn request(
    t: &Turn,
    m: &Investment,
    p: &Production,
    wave: usize,
) -> Option<(u8, String)> {
    let knobs = &t.policy.knobs;
    if !knobs.on("muster")
        || m.selling
        || m.destination.is_some()
        || crate::campaign::island::crossing(t)
    {
        return None;
    }
    // An army that arrives before the next refinery pays off decides the game.
    let rush = knobs.on("muster-rush")
        && crate::campaign::rushing(t)
        && t.w.count(&kind_codes(t.book, Kind::Refinery)) > 0;
    let mobile = t.w.count(BASIC_INFANTRY_CODES);
    let seen: usize = t.intel.knowledge.enemies.values().map(|p| p.crowd).sum();
    // Radiation wipes out a crowd of basic infantry at no loss.
    if t.intel
        .targets
        .iter()
        .any(|x| x.enemy && x.object.code == "DESO")
        // A garrison defends the yard, but it cannot march with the wave.
        || mobile >= wave && mobile + crate::shelters::crew(t)
            >= quota(knobs.get(P::EconomyMusterCap), seen, rush)
    {
        return None;
    }
    let code = recruit(t)?;
    let price = p.quote(t, code, "infantry")?;
    let free = p.forecast(t, HORIZON).free.min(t.w.cash.unwrap_or(0));
    let rush = rush || mobile < wave;
    let spare = if rush {
        free
    } else {
        free.saturating_sub(commitments(t, p))
            .saturating_sub(m.capital())
            .saturating_sub(knobs.get(P::EconomyMusterFloat))
    };
    if super::specialist::enough_pickets(t) && super::specialist::waits(t, price) {
        return None;
    }
    (spare >= price).then(|| (if rush { 236 } else { 219 }, code.to_owned()))
}

/// Cells a crowd can walk before the rival has answered it. Farther away the
/// same money earns more as a second refinery.
const REACH: i32 = 88;

/// Distance to the rival, averaged over the open guesses about his seat.
fn expected_walk(home: Cell, seat: Option<Cell>, leads: &[(Cell, u64)]) -> Option<i32> {
    let all = leads.iter().map(|x| x.1).sum::<u64>();
    if all == 0 {
        return seat.map(|p| p.d(home).isqrt());
    }
    let sum = leads
        .iter()
        .map(|(p, m)| u64::from(p.d(home).isqrt().unsigned_abs()) * m)
        .sum::<u64>();
    Some((sum / all) as i32)
}

/// The same against a house that the engine runs. A second of walking gives
/// a barracks full of conscripts the next defender, and two bunkers stand
/// before the crowd has come farther than this.
const DRILLED: i32 = 40;

/// The longest walk that still pays. Nothing limits it against the other
/// houses of the engine: they need longer for a guard than the crowd for the
/// longest way.
fn reach(engine: bool, conscripts: bool, usual: Option<i32>) -> Option<i32> {
    match (engine, conscripts) {
        (true, true) => Some(DRILLED),
        (true, false) => None,
        (false, _) => usual,
    }
}

/// Infantry expected during the march. Use the same subcell speed as
/// navigation. A stale trend should not be extrapolated for a whole match.
fn fresh(rate: u32, cells: i32, speed: i32) -> usize {
    let frames = (u64::from(cells.max(0) as u32) * buro_search::SCALE as u64)
        .div_ceil(speed.max(1) as u64)
        .min(3072);
    (u64::from(rate) * frames).div_ceil(1024) as usize
}

fn distance(t: &Turn) -> Option<i32> {
    if let Some(seat) = t.intel.knowledge.primary().and_then(|p| p.capital) {
        return Some(t.w.home.d(seat).isqrt());
    }
    expected_walk(t.w.home, t.map.atlas.opposite, &t.map.atlas.leads)
}

/// An inspected base can justify a longer walk. Until then keep the usual
/// scouting limit. The legacy matchup rules are only used for ablations.
fn guarded(t: &Turn, speed: i32, quota: usize) -> bool {
    let knobs = &t.policy.knobs;
    let usual = knobs.on("wave-reach").then_some(REACH);
    if !engine::adaptive(t) {
        return reach(
            knobs.on("engine-storm") && engine::mechanical(t),
            engine::conscripts(t),
            usual,
        )
        .zip(expected_walk(
            t.w.home,
            t.map.atlas.opposite,
            &t.map.atlas.leads,
        ))
        .is_some_and(|(limit, walk)| walk > limit);
    }
    let Some(walk) = distance(t) else {
        return false;
    };
    if knobs.on("engine-storm")
        && let Some(p) = engine::inspected(t)
    {
        let arrivals = fresh(p.recruits.unwrap_or_default(), walk, speed);
        let defenders = p.foot.max(p.crowd) + arrivals + p.ground_guns * SENTRY;
        if defenders * 3 > quota * 2 {
            return true;
        }
        if engine::light(p) {
            return false;
        }
    }
    usual.is_some_and(|limit| walk > limit)
}

/// Gate the actual departure too. Add only *new* reinforcements to the
/// observed peak, never compound an earlier forecast into the next one.
pub(crate) fn wave_opposition(
    t: &Turn,
    speed: i32,
    cells: i32,
    one: i64,
    seen: i64,
) -> Option<i64> {
    if response(t).stops_wave() {
        return None;
    }
    if !t.policy.knobs.on("engine-storm") {
        return Some(seen);
    }
    if !engine::adaptive(t) {
        return (!(engine::conscripts(t) && guarded(t, speed, 0))).then_some(seen);
    }
    let watch = engine::inspected(t);
    if cells > REACH && t.policy.knobs.on("wave-reach") && !watch.is_some_and(engine::light) {
        return None;
    }
    let Some(p) = watch else { return Some(seen) };
    let arrivals = fresh(p.recruits.unwrap_or_default(), cells, speed);
    Some(seen.saturating_add(one.saturating_mul(arrivals as i64)))
}

/// Prefer the same affordable type in the barracks and in the wave budget.
/// Units of another type (e.g. captured barracks) may arrive in any order.
fn recruit(t: &Turn) -> Option<&'static str> {
    BASIC_INFANTRY_CODES
        .iter()
        .copied()
        .filter(|c| {
            t.w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && text(a, "type") == *c)
        })
        .filter_map(|c| {
            let s = t.book.get(c, "infantry", 0, None);
            s.cost_known.then_some((s.price, c))
        })
        .min()
        .map(|(_, c)| c)
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WaveGoal {
    /// Mobile troops worth funding now, zero when the economy has moved on.
    pub(crate) train: usize,
    /// Minimum available column. Sight, time and strength still gate departure.
    pub(crate) launch: usize,
    pub(crate) local: bool,
}

fn wave_size(price: i32) -> usize {
    (4_200 / price.max(1)).min(42) as usize
}

const TRAIN_UNTIL: u32 = 4_600;

/// A blind opening must fund at least a launchable group. Scouting can
/// finish after the barracks has stopped receiving opening money.
fn wave_goal(t: &Turn) -> Option<WaveGoal> {
    // The transport manifest and local guard already have buyers. An
    // unreachable infantry column must not hold the factory or their cash.
    if crate::campaign::island::crossing(t) {
        return None;
    }
    if let Some(v) = t.intel.directive.volley {
        return Some(v.wave);
    }

    if !t.policy.knobs.on("first-wave") {
        return None;
    }
    // A full queue withdraws the offer while the soldiers already stand.
    let code = recruit(t).or_else(|| {
        BASIC_INFANTRY_CODES
            .iter()
            .copied()
            .filter(|c| t.w.count(&[*c]) > 0)
            .min_by_key(|c| crate::strategic::price(t.book.get(c, "infantry", 0, None)))
    })?;
    let soldier = t.book.get(code, "infantry", 0, None);
    let all = wave_size(crate::strategic::price(soldier));
    let local = t.w.multiple_rivals() && !t.policy.maritime();
    let reply = response(t);
    const MINIMUM: usize = 12;
    let launch = match (local, reply) {
        (true, _) => MINIMUM,
        (_, Reply::Probe) => (all / 2).max(MINIMUM),
        _ => (all * 2 / 3).max(MINIMUM),
    };
    let train = if t.w.frame > TRAIN_UNTIL
        || frugal::column(t)
        || frugal::establishing(t)
        || all < launch
        || engine::early_rival(t).is_some_and(|p| p.ground_guns > 1)
        || reply == Reply::AntiArmor
        || t.intel.knowledge.primary().is_some_and(|p| p.grounds > 3)
        || guarded(t, soldier.speed, all)
    {
        0
    } else if t.policy.knobs.on("wave-reach") && t.map.atlas.unsettled {
        (all / 2).max(launch)
    } else {
        all
    };
    Some(WaveGoal {
        train,
        launch,
        local,
    })
}

impl crate::combat::Activity {
    pub(crate) fn wave_goal(&self, t: &Turn) -> Option<WaveGoal> {
        *self.wave.get_or_init(|| wave_goal(t))
    }

    pub(crate) fn gathering(&self, t: &Turn) -> usize {
        self.wave_goal(t).map_or(0, |goal| goal.train)
    }
}

/// A sentry holds against about four soldiers, by the square law on stock
/// numbers, and it costs as much as five.
const SENTRY: usize = 4;

/// Whether the home guard is less than one and a half times the seen crowd.
/// The rival keeps training while the crowd walks, so parity comes too late.
fn outnumbered(seen: usize, own: usize, sentries: usize) -> bool {
    seen >= 12 && seen * 3 > (own + sentries * SENTRY) * 2
}

/// Delays the first war factory while an infantry rush outnumbers the home
/// guard. Its price buys twenty soldiers now, and its first tank would leave
/// the gate after the battle. The delay ends with a safe margin or with the rush.
pub(super) fn thrift(t: &Turn, gathering: usize) -> bool {
    // The wave leaves first. A crowd without armor still beats an armor
    // force that is not there yet.
    if t.w.count(BASIC_INFANTRY_CODES) * 10 < gathering * 9 {
        return true;
    }
    if super::specialist::first(t) {
        return true;
    }
    if !crate::campaign::rushing(t) {
        return false;
    }
    if t.policy.knobs.on("rush-refinery")
        && !t.map.atlas.oil_only
        && dock_first(
            t.w.frame,
            count_kind(t.w, t.book, Kind::Refinery),
            kind_codes(t.book, Kind::Refinery)
                .iter()
                .any(|c| t.w.offers.iter().any(|a| text(a, "type") == *c)),
        )
    {
        return true;
    }
    if !t.policy.knobs.on("rush-thrift") {
        return false;
    }
    let seen: usize = t.intel.knowledge.enemies.values().map(|p| p.crowd).sum();
    let sentries =
        t.w.bases
            .iter()
            .filter(|b| crate::shelters::armed(t, **b).is_some())
            .count();
    outnumbered(
        seen,
        t.w.count(BASIC_INFANTRY_CODES) + crate::shelters::crew(t),
        sentries,
    )
}

/// Between two crowds the second refinery comes first. It brings a worker
/// along, so it costs less than a factory with the same worker and doubles an
/// income that otherwise lets both sides rebuild at the same pace.
fn quiet(frame: u32, docks: usize, seen: usize, own: usize, sentries: usize, near: bool) -> bool {
    frame >= CALM && docks == 1 && !near && own + sentries * SENTRY >= seen
}

/// By then the first crowd has met the guns.
const CALM: u32 = 5_000;
/// A rival who keeps up the pressure this long does not stop for a dock.
const PRESSED: u32 = 14_000;

/// The factory leaves the building lane to the second refinery. Started
/// first, it takes two full harvests before anything comes back.
fn dock_first(frame: u32, docks: usize, offered: bool) -> bool {
    docks == 1 && offered && frame < PRESSED
}

pub(super) fn restock(t: &Turn) -> bool {
    if t.map.atlas.oil_only || !t.policy.knobs.on("rush-refinery") || !crate::campaign::rushing(t) {
        return false;
    }
    let guns =
        t.w.bases
            .iter()
            .filter(|b| crate::shelters::armed(t, **b).is_some())
            .count();
    let near =
        t.intel.targets.iter().any(|e| {
            e.enemy && e.danger > 0 && !e.stats.building && e.center().d(t.w.home) <= 24 * 24
        });
    quiet(
        t.w.frame,
        count_kind(t.w, t.book, Kind::Refinery),
        t.intel.knowledge.enemies.values().map(|p| p.crowd).sum(),
        t.w.count(BASIC_INFANTRY_CODES) + crate::shelters::crew(t),
        guns,
        near,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dear_soldiers_come_in_smaller_numbers() {
        assert_eq!(wave_size(100), 42);
        assert_eq!(wave_size(200), 21);
        assert_eq!(wave_size(0), 42);
    }

    #[test]
    fn blind_opening_funds_a_mobile_wave_before_reveal() {
        use crate::{
            geography::Geography, options::Options, rules::tests::compile, strategic::Intel,
            tracking::Registry,
        };
        use serde_json::json;

        let book = compile(
            "[InfantryTypes]\n1=E1\n2=E2\n3=INIT\n[E1]\nStrength=125\nPrimary=Gun\nCost=200\nSpeed=4\n[E2]\nStrength=125\nPrimary=Gun\nCost=100\nSpeed=4\n[INIT]\nStrength=125\nPrimary=Gun\nCost=200\nSpeed=4\n[BuildingTypes]\n1=NABNKR\n[NABNKR]\nCanBeOccupied=yes\nMaxNumberOccupants=10",
        );
        let policy = Options::parse(std::iter::empty()).unwrap().policy;
        for (code, needed, full) in [("E2", 28, 42), ("E1", 14, 21), ("INIT", 14, 21)] {
            let mut commander = crate::fronts::Commander::default();
            for (frame, blind, count, target, phase) in [
                (3184, true, full / 2, needed, "half"),
                (3200, true, needed - 1, needed, "short"),
                (3216, true, needed, needed, "blind"),
                (3232, false, needed, full, "reserved"),
                (4608, false, needed, 0, "reserved"),
                (4624, false, needed, 0, "split"),
                (4640, false, needed, 0, "ready"),
            ] {
                let occupied = phase == "reserved";
                let units = (0..count).map(|i| {
                    let x = if i == 0 && phase == "split" { 40 } else { 6 + i % 3 };
                    json!({"id":format!("u{i}"),"type":code,
                        "category":"infantry","x":x,"y":5+i/3,"health":100,"capabilities":["march"]})
                    }).collect::<Vec<_>>();
                let view = json!({"tick":frame/16,"frame":frame,"rally":[5,5],
                    "units":units,"enemies":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":[],
                    "buildings":[{"id":"b","type":"NABNKR","category":"building","x":5,"y":5,"occupants":3}],
                    "actions":[{"id":"a","kind":"produce","category":"infantry","type":code}],
                    "economy":{"credits":5000}});
                let w = World::read(&view).unwrap();
                let mut map = Geography::default();
                map.atlas.opposite = Some(Cell(45, 5));
                map.atlas.unsettled = blind;
                map.atlas.islets.push(Cell(42, 8));
                let t = Turn {
                    w: &w,
                    book: &book,
                    policy,
                    map: &map,
                    ids: &Registry::default().advance(&w, &book),
                    intel: &Intel::read(&w, &book, policy),
                };
                assert_eq!(crate::shelters::crew(&t), 3);
                let mut activity = crate::combat::Activity::default();
                let goal = activity.gathering(&t);
                assert_eq!(goal, target, "frame={frame} unit={code}");
                if frame == 3184 {
                    use crate::options::MatchMode;
                    for (mode, sealed) in
                        [(MatchMode::Megawealth, false), (MatchMode::Standard, true)]
                    {
                        let sea = Turn {
                            policy: crate::options::Policy {
                                mode,
                                sealed,
                                ..policy
                            },
                            ..t
                        };
                        assert!(crate::campaign::island::crossing(&sea));
                        if !sealed {
                            assert!(!crate::campaign::island::active(&sea));
                        }
                        let idle = crate::combat::Activity::default();
                        assert_eq!(idle.gathering(&sea), 0);
                        assert!(
                            request(&sea, &Investment::default(), &Production::default(), goal)
                                .is_none()
                        );
                        assert!(!thrift(&sea, 0));
                    }
                }
                let order = request(&t, &Investment::default(), &Production::default(), goal);
                assert_eq!(
                    order.is_some_and(|q| q == (236, code.to_owned())),
                    count < target,
                    "frame={frame} unit={code} count={count}"
                );
                let held = t.ids.id(w.units[0]);
                if occupied {
                    activity.occupied.insert(held);
                }
                commander.plan(&t, &mut activity);
                assert_eq!(
                    activity.events.contains(&"first_wave_departs"),
                    phase == "ready",
                    "phase={phase} frame={frame} unit={code} events={:?}",
                    activity.events
                );
                if occupied {
                    assert!(
                        !activity.assignments.contains_key(&held),
                        "reserved at {frame}"
                    );
                }
            }
        }
    }

    #[test]
    fn forecasts_follow_speed_and_stop_at_the_horizon() {
        // At 16 subcells per frame, 64 cells are 1024 frames.
        for (rate, cells, speed, want) in [
            (16, 64, 16, 16),
            (16, 64, 32, 8),
            (16, 64, 8, 32),
            (0, 100, 16, 0),
            (16, 0, 16, 0),
            (16, 1, 16, 1),
            (16, 500, 1, 48),
            (16, 500, 0, 48),
        ] {
            assert_eq!(
                fresh(rate, cells, speed),
                want,
                "rate={rate},cells={cells},speed={speed}"
            );
        }
    }

    #[test]
    fn the_reach_follows_the_guard_the_rival_can_train() {
        let usual = Some(REACH);
        assert_eq!(reach(false, false, usual), usual);
        assert_eq!(reach(true, false, usual), None, "no guard for a long time");
        assert_eq!(reach(true, true, usual), Some(DRILLED));
        // Another player's soldiers follow his plan, not a drill.
        assert_eq!(reach(false, true, usual), usual);
        assert_eq!(reach(false, false, None), None, "switched off");
    }

    #[test]
    fn a_far_rival_is_no_goal_for_a_crowd() {
        let home = Cell(39, 82);
        assert_eq!(expected_walk(home, None, &[]), None);
        assert_eq!(expected_walk(home, Some(Cell(146, 82)), &[]), Some(107));
        // Two guesses, and the near one is three times as likely.
        let leads = [(Cell(79, 82), 3), (Cell(119, 82), 1)];
        assert_eq!(expected_walk(home, None, &leads), Some(50));
    }

    #[test]
    fn the_second_dock_comes_before_the_first_factory() {
        assert!(dock_first(5_050, 1, true));
        assert!(!dock_first(5_050, 2, true), "there is a second one");
        assert!(!dock_first(5_050, 0, true), "the first one is not a second");
        assert!(!dock_first(5_050, 1, false), "nothing to wait for");
        assert!(!dock_first(PRESSED, 1, true), "armor cannot wait forever");
    }

    #[test]
    fn a_second_refinery_waits_for_a_quiet_moment() {
        // The guard with its guns matches the crowd and nobody is near.
        assert!(quiet(5_200, 1, 46, 24, 6, false));
        assert!(!quiet(5_200, 1, 49, 24, 6, false));
        assert!(!quiet(5_200, 1, 46, 24, 6, true));
        // Not before the first battle, and not a third one.
        assert!(!quiet(4_900, 1, 10, 40, 6, false));
        assert!(!quiet(5_200, 2, 10, 40, 6, false));
        assert!(!quiet(5_200, 0, 10, 40, 6, false));
    }

    #[test]
    fn the_factory_waits_only_while_the_crowd_is_larger() {
        assert!(outnumbered(28, 41, 0));
        assert!(!outnumbered(28, 42, 0));
        // Two sentries make up for eight soldiers.
        assert!(!outnumbered(28, 34, 2));
        // A patrol is not a rush.
        assert!(!outnumbered(11, 0, 0));
    }

    #[test]
    fn a_seen_crowd_raises_the_quota_but_only_to_twice_the_cap() {
        assert_eq!(quota(16, 0, false), 16);
        assert_eq!(quota(16, 20, false), 20);
        assert_eq!(quota(16, 90, false), 32);
    }

    #[test]
    fn a_rush_belief_prepares_for_soldiers_not_seen_yet() {
        assert_eq!(quota(16, 0, true), 32);
        assert_eq!(quota(16, 32, true), 40);
        assert_eq!(quota(16, 90, true), 48);
    }

    #[test]
    fn a_zero_cap_switches_the_rule_off() {
        for rush in [false, true] {
            assert_eq!(quota(0, 90, rush), 0);
            assert_eq!(quota(-3, 5, rush), 0);
        }
    }
}
