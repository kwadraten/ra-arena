//! Value contested territory by reachable supply, conversion risk, mineral
//! stock remaining and positional utility. Keeping an expedition covered is
//! independent from the opportunity to commit a separate attack column.
use super::*;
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
fn fallback(t: &Turn, p: Cell) -> Cell {
    let near = |m| {
        Cell(
            t.w.home.0 + (p.0 - t.w.home.0).signum() * m,
            t.w.home.1 + (p.1 - t.w.home.1).signum() * m,
        )
    };
    [near(7), near(5), near(3), t.w.home]
        .into_iter()
        .find(|&q| t.map.walk(q) && t.map.atlas.inside(q))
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
    let make = || fallback(t, goal);
    let Some(s) = s else {
        return make();
    };
    // A small change of route risk can flip the shortest path to the
    // opposite side of a map. Consider the existing camp independently of
    // today's cheapest path. Require real supply and a safe open footprint.
    let support = |p: Cell| {
        s.roots
            .iter()
            .map(|&q| q.d(p))
            .min()
            .unwrap_or_else(|| t.w.home.d(p))
            .isqrt()
    };
    let valid = |p: Cell, forward: bool| {
        let range = support(p);
        (6..=if forward { 44 } else { 22 }).contains(&range)
            && t.map.atlas.inside(p)
            && t.map.walk(p)
            && (!t.map.has_terrain() || s.reachable(p))
            && !t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0)
            && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            && s.risk(p) <= 350
            && local_risk(foes, p) < 200
            && p.d(goal) >= if forward { 26 * 26 } else { 32 * 32 }
            && t.w.bases.iter().all(|b| b.pos.d(p) > 12)
    };
    if hold && let Some(anchor) = old.filter(|&p| valid(p, true)) {
        return anchor;
    }
    let safe_old = old.filter(|&p| valid(p, prepared));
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
    let roots = s.roots.iter().take(12).flat_map(|&p| neighbors(p, 10));
    // Look on the present side of the map before dispersing to another
    // route. These alternatives still have to pass every threat check.
    let offsets = old
        .filter(|_| safe_old.is_none())
        .into_iter()
        .flat_map(|p| neighbors(p, 6).into_iter().chain(neighbors(p, 12)));
    s.route(goal)
        .take(128)
        .chain(roots)
        .chain(safe_old)
        .chain(offsets)
        .filter(|&p| valid(p, prepared))
        .min_by_key(|&p| {
            let moving = old.map_or(0, |c| {
                if c == p {
                    0
                } else {
                    7 + c.d(p).isqrt() * 2 / 3
                }
            });
            // Keep an unready reserve in reinforcement range even when a
            // remote expansion offers the shortest route to the opponent.
            let rear = if prepared {
                support(p) / 3
            } else {
                p.d(t.w.home).isqrt() * 3 / 2
            };
            (p.d(goal).isqrt() + rear + moving, p)
        })
        .unwrap_or_else(make)
}
