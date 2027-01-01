//! One finished item is worth more than three half-built ones. The engine
//! draws money for every open queue at once, so an empty purse leaves a
//! factory at eighty percent and a coil at sixty while the enemy walks in.
//! As long as the cash does not cover all open work, only the most useful
//! items that it does cover keep running and the others are held.
use super::*;
use crate::{
    combat::Activity,
    investment::Investment,
    production::Production,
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

/// Protect a time-critical first counter alongside the other urgent units.
const URGENT: i32 = 8;

/// Frames of work on a hundred credits of any item.
const PACE: i32 = 63;

/// Credits that arrive within so many frames. An item is not paid at once but
/// in small rates while it is built. The full price of a refinery lay in the
/// purse for a thousand frames, and the only war factory stood still beside it.
struct Flow<'a>(&'a dyn Fn(u32) -> i32);

impl Flow<'_> {
    /// Whether all of these lines can be paid to the end of each of them. A
    /// quarter of the income is left out, as a driver may be late.
    fn carries(&self, lines: &[Line], runs: &[bool], cash: i32) -> bool {
        let open = || {
            (lines.iter().zip(runs))
                .filter(|x| *x.1)
                .map(|x| x.0.rest.max(0))
        };
        open().all(|rest| {
            let due = open().fold(0_i32, |sum, r| sum.saturating_add(r.min(rest)));
            let frames = (rest.min(10_000) * PACE / 100).max(0) as u32;
            due <= cash.saturating_add((self.0)(frames) * 3 / 4)
        })
    }
}

/// Which lines keep running. The first one always does: every credit that
/// arrives has a destination. With `margin` the money left over by the lines
/// that are covered starts the next one, even if it cannot be finished yet.
/// Otherwise one dear item that waits for its full price leaves the purse
/// full and every line behind it idle.
fn choose(lines: &[Line], cash: i32, margin: bool, flow: Option<&Flow>) -> Vec<bool> {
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
        if !runs[i]
            && let Some(flow) = flow
        {
            runs[i] = true;
            runs[i] = flow.carries(lines, &runs, cash);
        }
    }
    runs
}

pub(super) fn weight(
    t: &Turn,
    m: &Investment,
    report: &Assessment,
    code: &str,
    category: &str,
    pressed: bool,
) -> i32 {
    // This also applies to a paused head with no new produce offer.
    // The first specialist can stop a wave before the fourth tower.
    let guard = report.pickets(t);
    if guard.urgent(t, code) || guard.alert() && specialist::first_answer(t, code) {
        return URGENT;
    }
    if let Some(rank) = report.weight(t, m, code) {
        return rank;
    }
    if let Some(rank) = frugal::factory_weight(t, m, code) {
        return rank;
    }
    if t.book.kind(code) == Kind::Factory && industry::rearm(t, m, report) {
        // Outrank a fresh rifleman. A near-complete soldier, the first
        // specialist and emergency defenses can still finish first.
        return 10;
    }
    let s = t.book.get(code, category, 0, None);
    let (hot, calm) = match t.book.kind(code) {
        Kind::Power if t.w.surplus.is_some_and(|v| v < 0) => (9, 9),
        Kind::Refinery if count_kind(t.w, t.book, Kind::Refinery) == 0 => (9, 9),
        _ if crate::raiders::urgent(t, code) || crate::swarm::urgent(t, code) => (URGENT, URGENT),
        _ if insurance::urgent(t, code) => (URGENT, URGENT),
        _ if armor::urgent(t, report, code) => (URGENT, URGENT),
        _ if flak::urgent(t, code) => (10, 10),
        // The men die at the door until he is dead.
        _ if report.escort(t).wanted() == Some(code) => (10, 10),
        _ if m.landing_gun() == Some(code) => (9, 9),
        _ if armor::pending(t, report, code) => (5, 5),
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
        _ if crate::outpost::fortify::rampart(t, m, code) => (URGENT, URGENT),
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
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
    screen: Option<&str>,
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
                        weight(t, m, &a.assessment, code, category, pressed)
                    },
                    nearly: done >= NEARLY && t.policy.knobs.on("queue-finish"),
                };
                (category, code, line)
            })
        })
        .collect::<Vec<_>>();
    let income = |frames: u32| p.receipt_estimate(frames);
    let flow = Flow(&income);
    let allocate = |lines: &[Line]| {
        choose(
            lines,
            cash,
            t.policy.knobs.on("queue-margin"),
            t.policy.knobs.on("cash-flow").then_some(&flow),
        )
    };
    let mut lines = open.iter().map(|x| x.2).collect::<Vec<_>>();
    let mut runs = allocate(&lines);
    // Retain the first counter only at the expense of ordinary growth.
    // Keep every funded safety queue and require a legal hold on the loser.
    if let Some(code) = screen
        && let Some(i) = open.iter().position(|&(cat, c, _)| cat == "vehicle" && c == code)
        && !runs[i]
        && lines[i].weight < URGENT
        && !out.iter().any(|(_, order)| {
            matches!(order, Offered(q) if q["kind"] == "cancel" && q["category"] == "vehicle")
        })
        && counter::keep_building(t, m, p, code, cash)
    {
        lines[i].weight = URGENT;
        let preferred = allocate(&lines);
        let can_yield = |(cat, item, line): (&str, &str, Line)| {
            cat == "building"
                && !line.nearly
                && (line.weight < URGENT || line.weight == DOCK)
                && matches!(t.book.kind(item), Kind::Refinery | Kind::Radar)
                && !a.colony.wants(item)
                && t.w.offers.iter().any(|q| {
                    q["kind"] == "hold" && q["category"] == cat && q["type"] == item
                })
        };
        if preferred[i] && open.iter().enumerate().all(|(j, &slot)| {
            !runs[j] || preferred[j] || can_yield(slot)
        }) {
            runs = preferred;
        }
    }
    let mut free = Vec::new();
    for ((category, _, _), run) in open.into_iter().zip(runs) {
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
    fn a_defended_interval_opens_and_funds_the_missing_factory_until_contact_returns() {
        use crate::{
            geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        };
        use serde_json::json;
        let book = compile(
            "[BuildingTypes]\n1=NACNST\n2=NAWEAP\n3=NALASR\n4=NAREFN\n[InfantryTypes]\n1=E2\n[VehicleTypes]\n1=HARV\n\
            [NACNST]\nConstructionYard=yes\nStrength=1000\n[NAWEAP]\nFactory=UnitType\nCost=2000\nStrength=1000\n\
            [NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nStrength=1000\n[HARV]\nHarvester=yes\nCost=1400\nStrength=1000\n\
            [NALASR]\nCost=500\nPrimary=Vulcan\nStrength=400\n[E2]\nCost=100\nPrimary=Vulcan\nStrength=125\n\
            [Vulcan]\nDamage=25\nRange=6\nROF=20\nWarhead=WH\n[WH]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%",
        );
        let mut market = Investment::default();
        let map = Geography::default();
        let mut reg = Registry::default();
        for (i, (case, n, x, expected)) in [
            ("before", 0, 0, false),
            ("first", 24, 20, false),
            ("clear", 0, 0, true),
            ("lost post", 0, 0, false),
            ("second", 6, 32, false),
            ("scout", 1, 34, true),
            ("inside", 1, 22, false),
            ("no driver", 0, 0, false),
            ("no power", 0, 0, false),
            ("rebuilt", 0, 0, false),
            ("renewed", 0, 0, true),
        ]
        .into_iter()
        .enumerate()
        {
            let mut base = vec![
                ("yard", "NACNST", 10, 10),
                ("ref", "NAREFN", 8, 9),
                ("a", "NALASR", 13, 7),
                ("b", "NALASR", 14, 10),
                ("c", "NALASR", 13, 13),
            ];
            if case == "rebuilt" {
                base.push(("shop", "NAWEAP", 15, 15));
            }
            let houses=base.into_iter().map(|(id,ty,x,y)|json!({"id":id,"type":ty,"category":"building","x":x,"y":y,"health":100,"online":case!="lost post"||id!="c"})).collect::<Vec<_>>();
            let enemies=(0..n).map(|j|json!({"id":format!("e{j}"),"type":"E2","category":"infantry","owner":"red","x":x,"y":10,"health":100})).collect::<Vec<_>>();
            let mut view = json!({"tick":600+i,"frame":9600+16*i,"rally":[10,10],"buildings":houses,
              "units":[{"id":"worker","type":"HARV","category":"vehicle","x":8,"y":12,"health":100}],
              "production":[],"terrain":[],"neutralBuildings":[],"enemies":enemies,"actions":[],
              "economy":{"credits":0,"powerOutput":if case=="no power"{0}else{300},"powerDrain":100}});
            if case == "no driver" {
                view["units"] = json!([]);
            }
            let w = World::read(&view).unwrap();
            let ids = reg.advance(&w, &book);
            let intel = Intel::read(&w, &book, Default::default());
            let turn = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy: Default::default(),
            };
            let mut a = Activity::default();
            market.observe(&turn, &mut a);
            let assessment = &a.assessment;
            assert_eq!(
                industry::rearm(&turn, &market, assessment),
                expected,
                "{case}"
            );
            assert_eq!(
                muster::thrift(&turn, &market, assessment, 20),
                !expected,
                "{case}"
            );
            let factory = line(
                2000,
                weight(&turn, &market, assessment, "NAWEAP", "building", true),
            );
            assert_eq!(
                choose(&[factory, line(100, 2)], 0, false, None),
                [expected, !expected],
                "{case}"
            );
            assert_eq!(
                choose(&[factory, line(500, URGENT)], 0, false, None),
                [false, true],
                "{case}"
            );
        }
    }

    #[test]
    fn the_second_miner_can_finish_between_waves_and_releases_the_purse_on_contact() {
        use crate::{
            atlas::Field,
            campaign::Country,
            geography::Geography,
            options::{Options, Policy},
            rules::tests::compile,
            strategic::Intel,
            tracking::Registry,
        };
        use serde_json::json;

        let book = compile(
            "[General]\nHarvestersPerRefinery=2,2,1\n[Riparius]\nValue=25\n\
             [BuildingTypes]\n1=GAREFN\n2=GAWEAP\n[VehicleTypes]\n1=CMIN\n[InfantryTypes]\n1=GGI\n\
             [GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[GAWEAP]\nFactory=UnitType\n\
             [CMIN]\nHarvester=yes\nCost=1400\n[GGI]\nCost=400\n",
        );
        let view = json!({"tick":700,"frame":11200,"rally":[20,20],
            "players":[{"own":true,"country":"French"},{"own":false,"human":true,"country":"Arabs"}],
            "buildings":[{"id":"ref","type":"GAREFN","category":"building","x":20,"y":20},
                         {"id":"shop","type":"GAWEAP","category":"building","x":17,"y":17}],
            "units":[{"id":"one","type":"CMIN","category":"vehicle","x":22,"y":20}],
            "actions":[{"id":"make","kind":"produce","category":"vehicle","type":"CMIN","cost":1400}],
            "production":[],"terrain":[],"neutralBuildings":[],"enemies":[],
            "economy":{"credits":0,"powerOutput":200,"powerDrain":100}});
        let w = World::read(&view).unwrap();
        let ids = Registry::default().advance(&w, &book);
        for (name, workers, alarm, cells, off, fund) in [
            ("between waves", 1, false, 100, None, true),
            ("contact", 1, true, 100, None, false),
            ("all clear", 1, false, 100, None, true),
            ("staffed", 2, false, 100, None, false),
            ("depleted", 1, false, 3, None, false),
            ("no staffing", 1, false, 100, Some("early-miner"), false),
            ("no industry", 1, false, 100, Some("industry"), false),
        ] {
            let mut g = Geography::default();
            g.atlas.fields.push(Field {
                pos: Cell(23, 21),
                cells,
                gems: 0,
            });
            let mut policy = Policy {
                short_game: Some(true),
                ..Policy::default()
            };
            if let Some(key) = off {
                policy.knobs = Options::parse(["--ablate", key].map(Into::into).to_vec())
                    .unwrap()
                    .policy
                    .knobs;
            }
            let mut intel = Intel::read(&w, &book, policy);
            intel.directive.country = Country::France;
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &g,
                book: &book,
                policy,
            };
            let mut m = Investment::default();
            m.active = workers;
            m.imminent = alarm;
            let report = Assessment::default();
            let priority = weight(&t, &m, &report, "CMIN", "vehicle", true);
            let worker = line(1400, priority);
            assert_eq!(
                choose(&[line(400, 8), worker], 0, false, None),
                [!fund, fund],
                "{name}"
            );
            assert_eq!(
                frugal::worker(&t, &m, &Production::default()),
                fund,
                "{name} nomination"
            );
            let last_shot = Line {
                nearly: true,
                ..line(35, 8)
            };
            assert_eq!(
                choose(&[worker, last_shot], 0, false, None),
                [false, true],
                "{name} finish"
            );
        }
    }

    #[test]
    fn the_last_coins_come_before_a_fresh_start() {
        // A hovercraft at 96 percent against the stream of robots.
        let boat = Line {
            nearly: true,
            ..line(36, 1)
        };
        assert_eq!(choose(&[line(600, 4), boat], 20, true, None), [false, true]);
        assert_eq!(
            choose(&[line(600, 4), line(36, 1)], 20, true, None),
            [true, false]
        );
        // A dear building of little use still waits, even near its end.
        let coil = Line {
            nearly: true,
            ..line(400, 1)
        };
        assert_eq!(choose(&[line(600, 4), coil], 20, true, None), [true, false]);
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
        assert_eq!(choose(&all, 3_000, true, None), [true, true, true]);
        assert_eq!(
            choose(&all[..1], 0, true, None),
            [true],
            "nothing to choose"
        );
        assert!(choose(&[], 0, true, None).is_empty());
    }

    #[test]
    fn an_empty_purse_finishes_the_nearest_useful_item() {
        // The factory at eighty percent against the coil that just began.
        let two = [line(400, 3), line(1_400, 3)];
        assert_eq!(choose(&two, 0, true, None), [true, false]);
        assert_eq!(choose(&two, 1_000, false, None), [true, false]);
        assert_eq!(
            choose(&two, 600, true, None),
            [true, false],
            "too little is left"
        );
        assert_eq!(choose(&two, 1_800, true, None), [true, true]);
    }

    #[test]
    fn a_stream_of_cheap_soldiers_does_not_starve_a_specialist() {
        let two = [line(100, 2), line(600, 6)];
        assert_eq!(choose(&two, 0, true, None), [false, true]);
    }

    #[test]
    fn urgency_beats_a_smaller_rest() {
        let two = [line(1_800, 9), line(500, 1)];
        assert_eq!(choose(&two, 100, true, None), [true, false]);
    }

    #[test]
    fn a_dear_item_does_not_lock_up_the_purse() {
        // A cannon almost done, a refinery and a destroyer.
        let all = [line(340, 3), line(2_000, 4), line(930, 1)];
        assert_eq!(choose(&all, 1_900, false, None), [true, false, false]);
        assert_eq!(choose(&all, 1_900, true, None), [true, true, false]);
        // The cannon keeps its money when the refinery has eaten the rest.
        assert_eq!(choose(&all, 500, true, None), [true, false, false]);
        assert_eq!(
            choose(&all, 2_700, true, None),
            [true, true, false],
            "the next tank"
        );
        assert_eq!(choose(&all, 3_200, true, None), [true, true, true]);
    }

    #[test]
    fn what_arrives_during_the_work_pays_for_a_second_line() {
        // As in the match: a refinery, a tank and a gun with two credits a frame.
        let all = [line(1_720, 12), line(693, 3), line(140, 1)];
        let rich = |frames: u32| 2 * frames as i32;
        let flow = Flow(&rich);
        assert_eq!(choose(&all, 1_770, true, None), [true, false, false]);
        assert_eq!(choose(&all, 1_770, true, Some(&flow)), [true, true, true]);
        // A poor house still finishes one thing after the other.
        assert_eq!(choose(&all, 200, true, Some(&flow)), [true, false, false]);
        let dry = |_: u32| 0;
        let none = Flow(&dry);
        assert_eq!(
            choose(&all, 1_770, true, Some(&none)),
            [true, false, false],
            "nobody brings anything"
        );
    }
}
