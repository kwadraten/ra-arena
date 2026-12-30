//! A house without a refinery lives on what is in its purse. The workers and
//! the ore are still there, and two thousand credits bring all of it back. A
//! game was lost with 1,900 credits, five workers and a full field: three
//! dolphins and a coil took the money, and the refinery came 13,000 frames late.
use super::*;
use crate::{combat::Activity, investment::Investment, production::Production};

/// The opening builds its first refinery in its own order.
const OPENING: u32 = 6_000;
/// Ore at home for which a refinery is worth its price.
const FIELD: i64 = 4_000;
/// Credits that the derricks bring in soon enough.
const SOON: i32 = 300;

/// Whether the refinery comes before everything else.
fn first(now: u32, refineries: usize, yards: usize, ore: i64) -> bool {
    now >= OPENING && refineries == 0 && yards > 0 && ore >= FIELD
}

pub(super) fn cut(t: &Turn) -> bool {
    t.policy.knobs.on("lifeline")
        && harbour::active(t)
        && first(
            t.w.frame,
            count_kind(t.w, t.book, Kind::Refinery),
            count_kind(t.w, t.book, Kind::ConYard),
            harbour::stock(t),
        )
}

/// Whether every worker is dead, and the purse does not pay for a new one
/// although one could be built. A house stood like that for 10,000 frames with
/// 24 credits and two refineries. `coming` is a refinery in the queue, which
/// brings a worker of its own.
fn stranded(
    now: u32,
    workers: usize,
    docks: usize,
    factories: usize,
    coming: bool,
    passive: bool,
) -> bool {
    now >= OPENING && workers == 0 && (docks > 0 && factories > 0 || coming) && !passive
}

/// The way to the next worker that costs least, by what is still to be paid:
/// himself, or a refinery that is already under way. Ties go to the refinery.
fn target(worker: Option<i32>, refinery: Option<i32>) -> Option<(bool, i32)> {
    match (worker, refinery) {
        (Some(w), Some(r)) if w < r => Some((false, w)),
        (_, Some(r)) => Some((true, r)),
        (Some(w), None) => Some((false, w)),
        (None, None) => None,
    }
}

/// Puts every credit into the first worker. What was paid for other things
/// comes back in full, and after that houses are sold for him. One refinery
/// stays. A house once sold its second refinery, and the thousand credits went
/// into a third one, a tank and an empty purse.
pub(super) fn worker<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    let count = |k| count_kind(t.w, t.book, k);
    // A deployed mine has a crew, even when no truck is on the road.
    let workers = m.active;
    let (docks, factories) = (count(Kind::Refinery), count(Kind::Factory));
    let queue = list(t.w.view, "production");
    let dock = |c: &str| t.book.kind(c) == Kind::Refinery;
    let coming = queue.iter().any(|q| dock(text(q, "type")));
    if !t.policy.knobs.on("last-miner")
        || harbour::active(t)
        || t.map.atlas.oil_only
        || !stranded(
            t.w.frame,
            workers,
            docks,
            factories,
            coming,
            m.recovering().is_some(),
        )
        || m.selling
    {
        return;
    }
    let Some(cash) = t.w.cash else {
        return;
    };
    let rest = |c: &str, category: &str, done| {
        let s = t.book.get(c, category, 0, None);
        s.cost_known.then(|| specialist::rest(s.price, done))
    };
    let miner = |c: &str| t.book.has_role(c, Role::Miner);
    let begun = |kind: &dyn Fn(&str) -> bool| {
        (queue.iter())
            .filter(|q| kind(text(q, "type")))
            .filter_map(|q| rest(text(q, "type"), text(q, "category"), num(q, "progress")))
            .min()
    };
    let price = (t.w.offers.iter())
        .filter(|o| o["kind"] == "produce" && miner(text(o, "type")))
        .filter_map(|o| rest(text(o, "type"), "vehicle", Some(0)))
        .min();
    let man = begun(&miner).or(price).filter(|_| docks > 0);
    let Some((refinery, left)) = target(man, begun(&dock)) else {
        return;
    };
    let gap = left - cash;
    if gap <= 0 {
        return;
    }
    let wanted = |c: &str| if refinery { dock(c) } else { miner(c) };
    let refunded = queue.iter().find_map(|q| {
        let c = text(q, "type");
        if wanted(c) || num(q, "progress").unwrap_or(0) <= 0 || q["state"] == "ready" {
            return None;
        }
        (t.w.offers.iter())
            .find(|x| x["kind"] == "cancel" && x["category"] == q["category"] && x["type"] == c)
    });
    if let Some(x) = refunded {
        out.push((252, Offered(x)));
        a.events.push("last_miner_cancel");
        return;
    }
    if !p.settled(t.w.frame) {
        return;
    }
    let houses: Vec<_> = (t.w.bases.iter())
        .filter(|b| !a.retiring.contains(&b.pos) && !a.colony.holds(b.pos))
        .filter_map(|&b| {
            let kind = t.book.kind(b.code);
            let rank = spare(kind, count(kind))?;
            let refund = t.book.refund(t.book.profile(b)).filter(|&n| n > 0)?;
            let order = t.w.actions(b).find(|x| x["kind"] == "sell")?;
            Some(((rank, refund), order))
        })
        .collect();
    let costs: Vec<_> = houses.iter().map(|h| h.0).collect();
    // Half a worker is worth nothing, and the last barracks still trains men.
    if costs.iter().map(|h| h.1).sum::<i32>() < gap {
        return;
    }
    if let Some(i) = pick(gap, &costs) {
        out.push((251, Offered(houses[i].1)));
        a.events.push("last_miner_sale");
    }
}

/// The order in which houses are given up for the first worker.
fn spare(kind: Kind, left: usize) -> Option<u8> {
    match kind {
        Kind::Refinery if left > 1 => Some(0),
        Kind::Barracks if left > 1 => Some(1),
        Kind::Radar | Kind::Lab | Kind::Repair => Some(1),
        Kind::Defense => Some(2),
        Kind::Barracks => Some(3),
        Kind::Power => Some(4),
        _ => None,
    }
}

/// What may still be ordered: the refinery and the current that it needs.
pub(super) fn keeps(t: &Turn, code: &str) -> bool {
    match t.book.kind(code) {
        Kind::Refinery => true,
        Kind::Power => {
            count_kind(t.w, t.book, Kind::Power) == 0 || t.w.surplus.is_some_and(|v| v < 0)
        }
        _ => false,
    }
}

/// The order in which houses are given up for it. A yard, a dock and the last
/// factory stay, because the money has to go somewhere afterwards.
fn rank(kind: Kind, left: usize) -> Option<u8> {
    match kind {
        Kind::Factory | Kind::Barracks if left > 1 => Some(0),
        Kind::Lab => Some(1),
        Kind::Defense => Some(2),
        Kind::Radar => Some(3),
        _ => None,
    }
}

/// The house that covers the gap with the least loss, or the one that brings
/// the most if none of them does.
fn pick(gap: i32, houses: &[(u8, i32)]) -> Option<usize> {
    let enough = (houses.iter().enumerate())
        .filter(|(_, h)| h.1 >= gap)
        .min_by_key(|(i, h)| (h.0, h.1, *i));
    enough
        .or_else(|| (houses.iter().enumerate()).max_by_key(|(i, h)| (h.1, usize::MAX - i)))
        .map(|x| x.0)
}

/// Sells one house at a time until the refinery can be paid.
pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    if !cut(t) || m.recovering().is_some() || m.selling || !p.settled(t.w.frame) {
        return;
    }
    let Some(cash) = t.w.cash else {
        return;
    };
    let codes = kind_codes(t.book, Kind::Refinery);
    let price = (codes.iter())
        .filter(|&&c| {
            let mut offers = t.w.offers.iter();
            offers.any(|o| o["kind"] == "produce" && text(o, "type") == c)
        })
        .map(|c| t.book.get(c, "building", 0, None).price)
        .min();
    let begun = (list(t.w.view, "production").iter())
        .find(|q| codes.contains(&text(q, "type")))
        .map(|q| {
            let s = t.book.get(text(q, "type"), "building", 0, None);
            specialist::rest(s.price, num(q, "progress"))
        });
    let Some(rest) = begun.or(price) else {
        return;
    };
    let gap = rest - cash;
    if gap <= SOON {
        return;
    }
    let houses: Vec<_> = (t.w.bases.iter())
        .filter(|b| !a.retiring.contains(&b.pos) && !a.colony.holds(b.pos))
        .filter_map(|&b| {
            let kind = t.book.kind(b.code);
            let rank = rank(kind, count_kind(t.w, t.book, kind))?;
            let refund = t.book.refund(t.book.profile(b)).filter(|&n| n > 0)?;
            let order = t.w.actions(b).find(|x| x["kind"] == "sell")?;
            Some(((rank, refund), order))
        })
        .collect();
    let costs: Vec<_> = houses.iter().map(|h| h.0).collect();
    if let Some(i) = pick(gap, &costs) {
        out.push((251, Offered(houses[i].1)));
        a.events.push("lifeline_sale");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_refinery_with_ore_in_the_field_comes_first() {
        assert!(first(25_000, 0, 1, 20_000));
        assert!(!first(25_000, 1, 1, 20_000), "one still works");
        assert!(!first(25_000, 0, 0, 20_000), "nobody can build it");
        assert!(!first(25_000, 0, 1, FIELD - 1), "nothing left to dig");
        assert!(!first(OPENING - 1, 0, 1, 20_000), "the opening knows best");
    }

    #[test]
    fn a_house_without_workers_gives_a_refinery_up() {
        assert!(stranded(9_984, 0, 2, 1, false, false));
        assert!(stranded(9_984, 0, 0, 0, true, false), "it brings its own");
        assert!(!stranded(9_984, 1, 2, 1, false, false), "one still drives");
        assert!(!stranded(9_984, 0, 0, 1, false, false), "nowhere to unload");
        assert!(!stranded(9_984, 0, 2, 0, false, false), "nobody builds him");
        assert!(
            !stranded(9_984, 0, 2, 1, false, true),
            "the yard comes first"
        );
        assert!(!stranded(OPENING - 1, 0, 2, 1, false, false));
    }

    #[test]
    fn the_nearest_worker_gets_all_of_the_money() {
        // A refinery at forty percent costs less than a new harvester.
        assert_eq!(target(Some(1_400), Some(1_200)), Some((true, 1_200)));
        assert_eq!(target(Some(1_400), Some(1_900)), Some((false, 1_400)));
        assert_eq!(target(None, Some(1_900)), Some((true, 1_900)));
        assert_eq!(target(Some(1_400), None), Some((false, 1_400)));
        assert_eq!(target(None, None), None);
        assert_eq!(spare(Kind::Refinery, 1), None);
        assert!(spare(Kind::Refinery, 2) < spare(Kind::Defense, 1));
        assert!(spare(Kind::Defense, 1) < spare(Kind::Barracks, 1));
        for kind in [Kind::ConYard, Kind::Factory] {
            assert_eq!(spare(kind, 3), None);
        }
    }

    /// The orders of a house without a worker. The queue holds a refinery and
    /// a tank, the pillbox and the barracks still stand.
    fn stranded_house(cash: i32, refinery: i32, tank: i32, docks: usize) -> Vec<String> {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=MTNK\n2=CMIN\n[BuildingTypes]\n1=GACNST\n2=GAREFN\n3=GAPILE\n4=GAWEAP\n5=GAPILL\n\
             [MTNK]\nStrength=300\nCost=700\nSpeed=6\n\
             [CMIN]\nStrength=400\nCost=1400\nHarvester=yes\nDock=GAREFN\n\
             [GACNST]\nStrength=1000\nCost=3000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAREFN]\nStrength=900\nCost=2000\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\n\
             [GAPILE]\nStrength=500\nCost=500\nFactory=InfantryType\n\
             [GAWEAP]\nStrength=1000\nCost=2000\nFactory=UnitType\n\
             [GAPILL]\nStrength=400\nCost=500\nIsBaseDefense=yes\nPrimary=Gun\n",
        );
        let house = |id: String, code: &str, x: usize| serde_json::json!({"id":id,"type":code,"category":"building","x":x,"y":5,"health":100});
        let mut houses = vec![
            house("yard".into(), "GACNST", 5),
            house("men".into(), "GAPILE", 15),
            house("cars".into(), "GAWEAP", 20),
            house("gun".into(), "GAPILL", 25),
        ];
        houses.extend((0..docks).map(|i| house(format!("dock{i}"), "GAREFN", 30 + 5 * i)));
        let mut actions = (houses.iter())
            .map(|h| {
                let id = h["id"].as_str().unwrap();
                serde_json::json!({"id":format!("sell-{id}"),"kind":"sell","unit":id})
            })
            .collect::<Vec<_>>();
        let mut queue = Vec::new();
        for (code, category, done) in [
            ("GAREFN", "building", refinery),
            ("MTNK", "vehicle", tank),
            ("CMIN", "vehicle", 0),
        ] {
            if done >= 0 {
                queue.push(serde_json::json!({"type":code,"category":category,"state":"paused","progress":done}));
                actions.push(serde_json::json!({"id":format!("no-{code}"),"kind":"cancel","type":code,"category":category}));
            }
        }
        let v = serde_json::json!({"tick":624,"frame":9_984,"rally":[5,5],"units":[],"maxOrdersPerStep":64,
            "actions":actions,"buildings":houses,"neutralBuildings":[],"production":queue,"enemies":[],
            "terrain":[],"economy":{"credits":cash,"powerOutput":200,"powerDrain":30}});
        let w = crate::world::World::read(&v).unwrap();
        let map = crate::geography::Geography::default();
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let intel = crate::strategic::Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Default::default(),
        };
        let mut out = Vec::new();
        let (m, p) = (Investment::default(), Production::default());
        worker(&t, &m, &p, &mut Activity::default(), &mut out);
        crate::execute::resolve(&w, out)
    }

    #[test]
    fn a_frozen_purse_melts_the_other_queues_first() {
        // As in the match: a refinery at 40 percent and a tank at 27.
        assert_eq!(stranded_house(33, 40, 27, 2), ["no-MTNK"]);
        assert_eq!(stranded_house(222, 40, -1, 2), ["sell-dock0"]);
        // It has just begun. Its money buys the harvester sooner.
        assert_eq!(stranded_house(33, 20, 27, 2), ["no-GAREFN"]);
        assert!(stranded_house(1_400, 20, 27, 2).is_empty(), "he is paid");
        // The pillbox is not enough, and both together are not either.
        assert!(stranded_house(300, 40, -1, 1).is_empty());
        assert_eq!(stranded_house(900, 40, -1, 1).len(), 1);
    }

    #[test]
    fn the_money_needs_a_factory_afterwards() {
        assert_eq!(rank(Kind::Factory, 1), None);
        assert_eq!(rank(Kind::Factory, 2), Some(0));
        for kind in [Kind::ConYard, Kind::Dock, Kind::Power, Kind::Refinery] {
            assert_eq!(rank(kind, 3), None);
        }
        assert!(rank(Kind::Lab, 1) < rank(Kind::Defense, 5));
    }

    #[test]
    fn one_house_that_is_enough_beats_a_dear_one() {
        // A second barracks, the lab and a cannon.
        let houses = [(0, 250), (1, 1_000), (2, 1_000)];
        assert_eq!(pick(200, &houses), Some(0));
        assert_eq!(pick(900, &houses), Some(1));
        assert_eq!(pick(1_800, &houses), Some(1), "the most of them");
        assert_eq!(pick(100, &[]), None);
    }

    /// Whether the rule applies, and what the island still orders.
    fn orders(refinery: bool, ore: i64, switches: &[&str]) -> (bool, Vec<&'static str>) {
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n1=DLPH\n2=CMIN\n[BuildingTypes]\n1=GACNST\n2=GAREFN\n3=GAPOWR\n\
             [DLPH]\nStrength=200\nCost=1000\nNaval=yes\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [GAREFN]\nStrength=900\nCost=2000\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nPower=-50\n\
             [CMIN]\nStrength=400\nHarvester=yes\nDock=GAREFN\n\
             [GAPOWR]\nStrength=750\nCost=800\nPower=200\n",
        );
        let mut houses = vec![
            serde_json::json!({"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100}),
            serde_json::json!({"id":"p","type":"GAPOWR","category":"building","x":9,"y":5,"health":100}),
        ];
        if refinery {
            houses.push(
                serde_json::json!({"id":"r","type":"GAREFN","category":"building",
                "x":5,"y":9,"health":100}),
            );
        }
        let v = serde_json::json!({"tick":2500,"frame":40_000,"rally":[5,5],"units":[],
            "actions":[],"buildings":houses,"neutralBuildings":[],"production":[],"enemies":[],
            "terrain":[{"x":12,"y":12,"kind":5,"ore":ore}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let m = Investment::default();
        let kept = ["GAREFN", "GAPOWR", "DLPH"]
            .into_iter()
            .filter(|c| harbour::keeps(&t, &m, &Default::default(), c))
            .collect();
        (cut(&t), kept)
    }

    #[test]
    fn only_the_refinery_is_ordered_until_it_stands() {
        assert_eq!(orders(false, 20_000, &[]), (true, vec!["GAREFN"]));
        // It stands again, or nothing is left to dig: the fleet goes on.
        assert!(!orders(true, 20_000, &[]).0);
        assert!(orders(true, 20_000, &[]).1.contains(&"DLPH"));
        assert!(!orders(false, 100, &[]).0);
        let off = orders(false, 20_000, &["--ablate", "lifeline"]);
        assert!(!off.0 && off.1.contains(&"DLPH"));
    }
}
