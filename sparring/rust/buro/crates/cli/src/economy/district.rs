//! Build and activate production close to an established forward district.
use super::*;
use crate::{combat::Activity, execute::Intent};

pub(super) fn bias(t: &Turn, m: &Investment, code: &str, p: Cell) -> i32 {
    let Some(hub) = m.hub else {
        return 0;
    };
    if !matches!(t.book.kind(code), Kind::Factory | Kind::Barracks) {
        return 0;
    }
    let size = t.book.get(code, "building", 0, None).footprint;
    let east = t.policy.knobs.on("site-plan") && t.book.kind(code) == Kind::Factory;
    let exit = if east {
        site::door(p, size)
    } else {
        Cell(p.0 + size.0 / 2, p.1 + size.1)
    };
    let exits = (-1..=1)
        .filter(|&k| {
            t.map.walk(if east {
                Cell(exit.0, exit.1 + k)
            } else {
                Cell(exit.0 + k, exit.1)
            })
        })
        .count();
    let blocked = t.w.bases.iter().any(|b| {
        t.book.kind(b.code) == Kind::Refinery
            && exit.d(crate::knowledge::unloading_pad(t.book, b.code, b.pos)) < 16
    });
    if exits == 0 || blocked {
        return 20000;
    }
    10 * hub.d(p).min(1600)
}

pub(super) fn order(t: &Turn, m: &Investment) -> Option<(u8, Kind)> {
    let w = t.w;
    if m.selling || m.destination.is_some() || m.recovering().is_some() {
        return None;
    }
    if let Some(p) = m.field_depot().or(m.depot_goal)
        && !w.bases.iter().any(|b| {
            t.book.kind(b.code) == Kind::Refinery
                && crate::knowledge::unloading_pad(t.book, b.code, b.pos).d(p) < 324
        })
        && (m.field_depot().is_some() || m.hub.is_some() && !m.imminent && w.count(TANK) >= 2)
    {
        return Some((244, Kind::Refinery));
    }
    let hub = m.hub?;
    let near = |kind: Kind| {
        w.bases
            .iter()
            .any(|b| t.book.kind(b.code) == kind && hub.d(b.pos) <= 18 * 18)
    };
    if !near(Kind::Refinery)
        || m.active < 2
        || w.count(TANK) < 2
        || t.intel.directive.trade.active()
    {
        return None;
    }
    let kind = if !near(Kind::Factory) {
        Kind::Factory
    } else if !near(Kind::Barracks) {
        Kind::Barracks
    } else {
        return None;
    };
    let codes = kind_codes(t.book, kind);
    let code = codes.iter().copied().find(|&code| {
        w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == code)
    })?;
    let s = t.book.get(code, "building", 0, None);
    if w.surplus.unwrap_or_default() + s.power < 0 {
        return Some((246, Kind::Power));
    }
    if w.cash.unwrap_or(0) < s.price / 3 && m.imminent {
        return None;
    }
    Some((241, kind))
}

pub(super) fn select<'a>(
    t: &Turn<'_, 'a>,
    m: &Investment,
    relay: &crate::relay::Requests,
    a: &mut Activity,
    out: &mut Plan<'a>,
) {
    let Some(hub) = m.hub else {
        return;
    };
    if t.w.frame % 128 >= 16 || m.recovering().is_some() {
        return;
    }
    for (kind, is_barracks) in [(Kind::Factory, false), (Kind::Barracks, true)] {
        if count_kind(t.w, t.book, kind) < 2
            || is_barracks
                && (relay.staging
                    || relay.engineer
                    || out
                        .iter()
                        .any(|(_, o)| matches!(o, Intent::Stance(_, "primary_factory"))))
        {
            continue;
        }
        let best =
            t.w.bases
                .iter()
                .filter(|b| {
                    t.book.kind(b.code) == kind
                        && b.hp.unwrap_or(100) > 35
                        && b.pos.d(hub) <= 18 * 18
                        && !a.retiring.contains(&b.pos)
                })
                .min_by_key(|b| (b.can("primary_factory"), hub.d(b.pos)));
        if let Some(&b) = best
            && b.can("primary_factory")
        {
            out.push((238, Intent::Stance(b, "primary_factory")));
            a.events.push("district_primary");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, options::Policy, rules::Book, strategic::Intel, tracking::Registry,
    };
    use serde_json::json;
    #[test]
    fn production_moves_forward_in_order_and_leaves_relay_alone() {
        let mut v = json!({"tick":64,"frame":1024,"rally":[3,5],"units":[
            {"id":"a","type":"HTNK","category":"vehicle","x":32,"y":20},
            {"id":"b","type":"HTNK","category":"vehicle","x":33,"y":20}],
            "buildings":[{"id":"old","type":"NAWEAP","category":"building","x":4,"y":4},
            {"id":"rear","type":"NAHAND","category":"building","x":8,"y":7},
            {"id":"ref","type":"NAREFN","category":"building","x":54,"y":29}],
            "enemies":[],"terrain":[],"production":[],"neutralBuildings":[],
            "actions":[{"id":"wf","kind":"produce","type":"NAWEAP","category":"building"},
            {"id":"bar","kind":"produce","type":"NAHAND","category":"building"}],
            "economy":{"credits":2600,"powerOutput":400,"powerDrain":100}});
        let book = Book::default();
        let map = Geography::default();
        let mut m = Investment::default();
        m.hub = Some(Cell(50, 30));
        m.active = 2;
        for stage in 0..=3 {
            if stage == 1 || stage == 2 {
                let code = if stage == 1 { "NAWEAP" } else { "NAHAND" };
                v["buildings"].as_array_mut().unwrap().push(json!({"id":code,"type":code,"category":"building","x":47+stage*4,"y":34,"capabilities":["primary_factory"]}));
            }
            if stage == 2 {
                v["buildings"][3]["capabilities"] = json!([]);
            }
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let policy = Policy::default();
            let intel = Intel::read(&w, &book, policy);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let expected = match stage {
                0 => Some(Kind::Factory),
                1 => Some(Kind::Barracks),
                _ => None,
            };
            assert_eq!(order(&t, &m).map(|x| x.1), expected);
            let mut plan = vec![];
            let relay = crate::relay::Requests {
                staging: stage == 3,
                ..Default::default()
            };
            select(&t, &m, &relay, &mut Activity::default(), &mut plan);
            let orders = crate::execute::resolve(&w, plan);
            match stage {
                1 => assert_eq!(orders, ["r:64:primary_factory:NAWEAP"]),
                2 => assert_eq!(orders, ["r:64:primary_factory:NAHAND"]),
                _ => assert!(orders.is_empty()),
            }
        }
    }
}
