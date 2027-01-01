//! Value contested territory by reachable supply, conversion risk, mineral
//! stock remaining and positional utility. Keeping an expedition covered is
//! independent from the opportunity to commit a separate attack column.
use super::*;
use buro_strategy::deployment::{self, Site as CampSite, Task};
use std::collections::BTreeMap;

pub(super) fn escort_request(t: &Turn, m: &Investment) -> (Option<Cell>, Option<Cell>) {
    if !t.policy.knobs.on("expansion") {
        return (None, None);
    }
    let request = m.escort_goal(t.w.frame).or(m.destination);
    let vehicle =
        t.w.units
            .iter()
            .filter(|u| t.book.yard_for(u.code).is_some())
            .filter(|u| {
                request.is_some()
                    || t.w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 0
                        && u.pos.d(t.w.home) > 100
            })
            .min_by_key(|u| request.map_or(u.pos.d(t.w.home), |p| p.d(u.pos)))
            .map(|o| o.pos);
    (vehicle.or(request), request)
}

pub(super) struct Districts {
    pub points: Vec<Cell>,
    pub data: Vec<District>,
}

#[derive(Default)]
struct Site {
    stock: i32,
    asset: i32,
    gate: bool,
}

fn local_risk(foes: &[Sighting], p: Cell) -> i32 {
    foes.iter()
        .filter(|e| e.quality >= 30 && e.pos.d(p) <= (e.radius + 5).pow(2))
        .map(|e| e.force())
        .sum::<i32>()
        .min(300000)
}
/// Price a short mining interruption once, in the nearest working district.
/// Income, unlike ore in the ground, depends on a live worker. A sighting
/// heading out of the field can still guide reconnaissance, never this bid.
fn disruption(t: &Turn, sites: &mut BTreeMap<Cell, Site>) {
    if !t.policy.knobs.on("campaign-pressure") || t.intel.directive.local_pressure > 0 {
        return;
    }
    for c in t
        .intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| {
            c.seen == t.w.frame
                && c.quality > 0
                && c.health > 0
                && !c.fixed
                && t.book.has_role(&c.code, UnitRole::Miner)
        })
        .take(16)
    {
        let stats = t.book.get(&c.code, &c.category, 0, None);
        let next = crate::memory::projected(c, t.w.frame, stats.speed).unwrap_or(c.cell);
        let Some((_, site)) = sites
            .iter_mut()
            .filter(|(p, site)| {
                site.stock > 0
                    && p.d(t.w.home) > 16 * 16
                    && p.d(c.cell) <= 9 * 9
                    && p.d(next) <= 12 * 12
            })
            .min_by_key(|(p, _)| (p.d(c.cell), p.d(next), **p))
        else {
            continue;
        };
        // Two forecast intervals. Do not add an assumed kill, or multiply
        // the same patrol's benefit by every truck queuing for this field.
        let wage = crate::memory::mineral_yield(stats, c, t.book, t.map) * 192 / 900;
        site.asset = site.asset.max(wage.clamp(0, i64::from(site.stock)) as i32);
    }
}

fn zones(
    t: &Turn,
    m: &Investment,
    s: &Survey,
    goal: Option<Cell>,
    requested: Option<Cell>,
) -> BTreeMap<Cell, Site> {
    let mut sites = BTreeMap::<Cell, Site>::new();
    if let Some(p) = requested {
        sites.entry(p).or_default().asset =
            crate::knowledge::site_asset(crate::knowledge::SiteAsset::Requested);
    }
    for f in t.map.atlas.fields.iter().filter(|f| f.cells > 0).take(96) {
        let left = m
            .remaining(f.pos)
            .map_or(f.cells, |(held, _, _)| held.clamp(0, f.cells));
        if left < 3 {
            continue;
        }
        let (ore, gems) = t
            .map
            .atlas
            .bales(f.pos)
            .unwrap_or(((f.cells - f.gems).max(0) * 5, f.gems * 5));
        let total = (i64::from(ore) * i64::from(t.book.ore)
            + i64::from(gems) * i64::from(t.book.gems))
        .clamp(0, 1_000_000);
        let stock = (total * i64::from(left) / i64::from(f.cells)) as i32;
        let held =
            t.w.bases
                .iter()
                .any(|o| t.book.kind(o.code) == Kind::Refinery && f.pos.d(o.pos) <= 169);
        let rated = t.intel.directive.position.control(f.pos, i64::from(stock));
        sites.entry(f.pos).or_default().stock = if held {
            0
        } else {
            rated.clamp(0, 1_000_000) as i32
        };
    }
    for (name, p) in t.map.atlas.sites.iter().take(48) {
        if t.w.bases.iter().any(|b| b.pos == *p) {
            continue;
        }
        let worth = crate::knowledge::site_worth(name.as_str());
        sites.entry(*p).or_default().asset = worth;
    }
    if let Some(g) = goal {
        for &(target, p) in &t.intel.directive.position.approaches_to_guard {
            if target.d(g) < 196 && p.d(g) >= 24 * 24 {
                let site = sites.entry(p).or_default();
                site.gate = true;
                site.asset = site.asset.max(crate::knowledge::site_asset(
                    crate::knowledge::SiteAsset::ApproachGate,
                ));
            }
        }
        let mut gates = s
            .gates()
            .filter(|p| p.d(g) >= 625 && p.d(t.w.home) >= 100)
            .map(|p| (p.d(g).isqrt() + p.d(t.w.home).isqrt(), p))
            .collect::<Vec<_>>();
        gates.sort_unstable();
        for (_, p) in gates.into_iter().take(16) {
            let item = sites.entry(p).or_default();
            item.gate = true;
            item.asset = item.asset.max(crate::knowledge::site_asset(
                crate::knowledge::SiteAsset::CrossingGate,
            ));
        }
    }
    disruption(t, &mut sites);
    sites
}
pub(super) struct Context<'a> {
    pub goal: Option<Cell>,
    pub requested: Option<Cell>,
    pub previous: Option<Cell>,
    pub market: &'a Investment,
    pub survey: &'a Survey,
    pub foes: &'a [Sighting<'a>],
}
impl Context<'_> {
    pub fn candidates(&self, t: &Turn) -> Districts {
        let mut out = Districts {
            points: Vec::new(),
            data: Vec::new(),
        };
        for (p, site) in zones(t, self.market, self.survey, self.goal, self.requested) {
            if p.d(t.w.home) <= 100 || site.stock == 0 && site.asset == 0 {
                continue;
            }
            let Some(mut d) = self.survey.site(p) else {
                continue;
            };
            let requested = self.requested.is_some_and(|q| p.d(q) <= 49);
            let avoid = self.foes.iter().any(|e| {
                e.fixed
                    && matches!(t.book.kind(e.name), Kind::ConYard | Kind::Factory)
                    && e.pos.d(p) <= 400
                    && e.quality >= 35
            });
            d.resource = site.stock;
            d.asset = site.asset;
            d.gate |= site.gate;
            d.current = self.previous == Some(p);
            d.escort = requested;
            d.urgent = requested || self.market.next_field == Some(p);
            d.exposed = avoid
                || t.w.frame < 2400 && !requested && d.distance > 34
                || self.goal.is_some_and(|x| x.d(p) < 24 * 24)
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(p));
            d.hazard = d.hazard.max(local_risk(self.foes, p));
            out.points.push(p);
            out.data.push(d);
        }
        out
    }
}
fn ground(t: &Turn, survey: Option<&Survey>, p: Cell) -> Option<i32> {
    if !t.map.atlas.inside(p)
        || !t.map.walk(p)
        || t.map.has_terrain() && survey.is_some_and(|s| !s.reachable(p))
        || t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0)
    {
        return None;
    }
    t.intel.ground_cost(p)
}
fn fallback(t: &Turn, survey: Option<&Survey>, p: Cell) -> Cell {
    let near = |m| {
        Cell(
            t.w.home.0 + (p.0 - t.w.home.0).signum() * m,
            t.w.home.1 + (p.1 - t.w.home.1).signum() * m,
        )
    };
    let mut sites = Vec::with_capacity(4);
    for q in [near(7), near(5), near(3), t.w.home] {
        if let Some(exposure) = ground(t, survey, q)
            && !crate::fronts::inside_base(t, q)
        {
            sites.push(CampSite {
                at: (q.0, q.1),
                exposure,
                task: Task::Fallback {
                    goal: q.d(p).isqrt(),
                },
            });
        }
    }
    deployment::choose(t.policy.algorithms.deployment, &sites)
        .map(|(x, y)| Cell(x, y))
        .unwrap_or(t.w.home)
}
pub(super) fn stage(
    t: &Turn,
    s: Option<&Survey>,
    goal: Cell,
    foes: &[Sighting],
    prepared: bool,
    old: Option<Cell>,
    hold: bool,
) -> Cell {
    let make = || fallback(t, s, goal);
    let Some(s) = s else {
        return make();
    };
    // A small change of route risk can flip the shortest path to the
    // opposite side of a map. Consider the existing camp independently of
    // today's cheapest path. Require real supply and a safe open footprint.
    let candidate = |p: Cell, forward: bool| {
        let exposure = ground(t, Some(s), p)?;
        let supply = s
            .roots
            .iter()
            .map(|&q| q.d(p))
            .min()
            .unwrap_or_else(|| t.w.home.d(p))
            .isqrt();
        let distance = p.d(goal);
        if !(6..=if forward { 44 } else { 22 }).contains(&supply)
            || distance < if forward { 26 * 26 } else { 32 * 32 }
            || s.risk(p) > 350
            || local_risk(foes, p) >= 200
            || t.w.bases.iter().any(|b| b.pos.d(p) <= 12)
        {
            return None;
        }
        Some(CampSite {
            at: (p.0, p.1),
            exposure,
            task: Task::Camp {
                goal: distance.isqrt(),
                supply,
                home: p.d(t.w.home).isqrt(),
                shift: old.map_or(0, |c| c.d(p).isqrt()),
                prepared,
            },
        })
    };
    let safe_old = old.and_then(|p| candidate(p, prepared || hold));
    if hold && let Some(site) = safe_old {
        return Cell(site.at.0, site.at.1);
    }
    let neighbors = |p: Cell, span: i32| {
        [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ]
        .map(|(x, y)| Cell(p.0 + span * x, p.1 + span * y))
    };
    // Sample supply rings independently of the shortest route. The survey
    // rejects disconnected sites. Live fire, travel and stability rank them.
    let rings: &[i32] = if prepared {
        &[10, 20, 30, 40]
    } else {
        &[10, 20]
    };
    let mut sites = Vec::with_capacity(s.roots.len().min(12) * rings.len() * 8 + 16);
    let roots = s
        .roots
        .iter()
        .take(12)
        .flat_map(|&p| rings.iter().flat_map(move |&r| neighbors(p, r)));
    let offsets = old
        .filter(|_| safe_old.is_none())
        .into_iter()
        .flat_map(|p| neighbors(p, 6).into_iter().chain(neighbors(p, 12)));
    sites.extend(
        roots
            .chain(offsets)
            .filter(|&p| Some(p) != old)
            .filter_map(|p| candidate(p, prepared)),
    );
    sites.extend(safe_old);
    deployment::choose(t.policy.algorithms.deployment, &sites)
        .map(|(x, y)| Cell(x, y))
        .unwrap_or_else(make)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geography::Geography, rules::Book, strategic::Intel, tracking::Registry};

    #[test]
    fn only_the_live_workers_nearest_unclaimed_field_gets_one_income_bid() {
        let v = json!({"tick":300,"frame":4800,"rally":[5,18],"units":[],"actions":[],"terrain":[],
            "buildings":[{"id":"yard","type":"NACNST","category":"building","x":5,"y":18}],
            "production":[],"enemies":[],"neutralBuildings":[]});
        let w = World::read(&v).unwrap();
        let map = Geography::default();
        let book = crate::rules::tests::compile(
            "[VehicleTypes]\n49=HARV\n[HARV]\nHarvester=yes\nStorage=20\nStrength=1000\nSpeed=4",
        );
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        let mut worker = crate::memory::Contact::house("HARV", Cell(39, 18));
        worker.fixed = false;
        worker.category = "vehicle".into();
        worker.seen = w.frame;
        let field = Cell(40, 18);
        let adjacent = Cell(44, 18);
        for case in ["one", "two", "depleted", "old", "dead", "alarm", "home"] {
            intel.knowledge.contacts = vec![worker.clone()];
            intel.directive.local_pressure = i64::from(case == "alarm");
            let contacts = &mut intel.knowledge.contacts;
            match case {
                "two" => contacts.push(worker.clone()),
                "old" => contacts[0].seen -= 16,
                "dead" => contacts[0].health = 0,
                "home" => contacts[0].cell = w.home,
                _ => {}
            }
            let t = Turn {
                w: &w,
                map: &map,
                book: &book,
                ids: &ids,
                intel: &intel,
                policy: Default::default(),
            };
            let mut sites = [field, adjacent, w.home]
                .map(|p| {
                    (
                        p,
                        Site {
                            stock: 5000,
                            ..Default::default()
                        },
                    )
                })
                .into_iter()
                .collect::<BTreeMap<_, _>>();
            if case == "depleted" {
                sites.get_mut(&field).unwrap().stock = 0;
            }
            disruption(&t, &mut sites);
            let price = crate::memory::mineral_yield(
                book.get("HARV", "vehicle", 0, None),
                &worker,
                &book,
                &map,
            ) * 192
                / 900;
            assert!(price > 0);
            assert_eq!(
                sites[&field].asset,
                if matches!(case, "one" | "two") {
                    price as i32
                } else {
                    0
                },
                "{case}"
            );
            assert_eq!(
                sites[&adjacent].asset,
                if case == "depleted" { price as i32 } else { 0 },
                "{case}"
            );
            assert_eq!(sites[&w.home].asset, 0);
        }
    }

    #[test]
    fn failed_selector_cannot_fall_back_inside_the_yard_or_across_water() {
        let v = json!({"tick":0,"frame":0,"rally":[8,20],"units":[],"actions":[],"terrain":[],
            "buildings":[{"id":"yard","type":"NACNST","category":"building","x":8,"y":20}],
            "production":[],"enemies":[],"neutralBuildings":[]});
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.atlas.map_hash = "a".repeat(64);
        map.atlas.rules_hash = "b".repeat(64);
        let rows = (1..48)
            .flat_map(|y| [[y, 1, 11, 65, 0], [y, 12, 3, 4, 0], [y, 15, 60, 65, 0]])
            .collect::<Vec<_>>();
        map.import(
            &json!({"schema":1,"theater":"SYN","source":map.atlas.map_hash,
            "rules":map.atlas.rules_hash,"rows":rows}),
        )
        .unwrap();
        map.update(&w);
        let book = Book::default();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let mut t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let survey = Board::default()
            .survey(&t, &[], book.get("HTNK", "vehicle", 0, None))
            .unwrap();
        let goal = Cell(50, 20);
        assert!(!survey.reachable(Cell(15, 20)));
        assert!(survey.reachable(Cell(11, 20)));
        t.policy.algorithms.deployment = |_| Some(usize::MAX);
        assert_eq!(fallback(&t, Some(&survey), goal), Cell(11, 20));
        t.policy.algorithms.deployment = |_| None;
        assert_eq!(fallback(&t, Some(&survey), goal), Cell(11, 20));
        assert_eq!(fallback(&t, None, goal), Cell(15, 20));
    }
}
