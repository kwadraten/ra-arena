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
/// 24 credits and two refineries.
fn stranded(now: u32, workers: usize, docks: usize, factories: usize, passive: bool) -> bool {
    now >= OPENING && workers == 0 && docks > 0 && factories > 0 && !passive
}

/// Sells a house for the first worker. One refinery stays for him.
pub(super) fn worker<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    p: &Production,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    let count = |k| count_kind(t.w, t.book, k);
    let workers = t.w.count_codes(t.book.codes_of_role(Role::Miner));
    let (docks, factories) = (count(Kind::Refinery), count(Kind::Factory));
    if !t.policy.knobs.on("last-miner")
        || harbour::active(t)
        || t.map.atlas.oil_only
        || !stranded(
            t.w.frame,
            workers,
            docks,
            factories,
            m.recovering().is_some(),
        )
        || m.selling
        || !p.settled(t.w.frame)
    {
        return;
    }
    let Some(cash) = t.w.cash else {
        return;
    };
    let rest = |c: &str, done| {
        let s = t.book.get(c, "vehicle", 0, None);
        s.cost_known.then(|| specialist::rest(s.price, done))
    };
    let miner = |c: &str| t.book.has_role(c, Role::Miner);
    let begun = (list(t.w.view, "production").iter())
        .filter(|q| miner(text(q, "type")))
        .filter_map(|q| rest(text(q, "type"), num(q, "progress")))
        .min();
    let price = (t.w.offers.iter())
        .filter(|o| o["kind"] == "produce" && miner(text(o, "type")))
        .filter_map(|o| rest(text(o, "type"), Some(0)))
        .min();
    let Some(gap) = begun.or(price).map(|n| n - cash).filter(|&n| n > 0) else {
        return;
    };
    let houses: Vec<_> = (t.w.bases.iter())
        .filter(|b| !a.retiring.contains(&b.pos) && !a.colony.holds(b.pos))
        .filter_map(|&b| {
            let rank = match t.book.kind(b.code) {
                Kind::Refinery if docks > 1 => 0,
                Kind::Radar | Kind::Lab | Kind::Repair => 1,
                Kind::Barracks if count(Kind::Barracks) > 1 => 1,
                Kind::Defense => 2,
                _ => return None,
            };
            let refund = t.book.refund(t.book.profile(b)).filter(|&n| n > 0)?;
            let order = t.w.actions(b).find(|x| x["kind"] == "sell")?;
            Some(((rank, refund), order))
        })
        .collect();
    let costs: Vec<_> = houses.iter().map(|h| h.0).collect();
    if let Some(i) = pick(gap, &costs) {
        out.push((251, Offered(houses[i].1)));
        a.events.push("last_miner_sale");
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
        assert!(stranded(9_984, 0, 2, 1, false));
        assert!(!stranded(9_984, 1, 2, 1, false), "one still drives");
        assert!(!stranded(9_984, 0, 0, 1, false), "nowhere to unload");
        assert!(!stranded(9_984, 0, 2, 0, false), "nobody can build him");
        assert!(!stranded(9_984, 0, 2, 1, true), "the yard comes first");
        assert!(!stranded(OPENING - 1, 0, 2, 1, false));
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
            .filter(|c| harbour::keeps(&t, &m, c))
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
