//! Static cash sites are scouting destinations. The original map says
//! nothing about current ownership, whether a grant is still available, or
//! which capture token is legal. Confirm each of those from a new view.
use super::*;
use crate::execute::{Dispatch, Issued};
use crate::rules::Stats;
use std::collections::BTreeSet;
mod escort;

const HORIZON: i64 = 10800;
const LIMIT: usize = 2;
const WALK: u8 = 185;

/// A live home well takes precedence over the survey list, even when a
/// partial snapshot omits it or lists many remote sites first.
pub(crate) fn home_oil_opening(t: &Turn, a: &Activity) -> Option<Cell> {
    *a.assessment.home_oil.get_or_init(|| {
        let w = t.w;
        if w.frame >= 3800
            || t.policy.maritime()
            || !(w.multiple_rivals() || t.map.atlas.authored())
            || w.count_codes(t.book.codes_of_kind(Kind::Oil)) != 0
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
        {
            return None;
        }
        let site = w
            .targets
            .values()
            .filter(|e| {
                e.hp != Some(0)
                    && w.home.d(e.pos) <= 9 * 9
                    && !w.enemy(e.id)
                    && t.book.kind(e.code) == Kind::Oil
            })
            .map(|e| e.pos)
            .min_by_key(|&p| (w.home.d(p), p))?;
        (!t.intel.targets.iter().any(|q| {
            q.enemy
                && t.book.kind(q.object.code) == Kind::ConYard
                && q.center().d(site) <= w.home.d(site)
        }))
        .then_some(site)
    })
}

pub(super) fn island(t: &Turn) -> bool {
    t.policy.maritime()
        && (t.intel.directive.opening == crate::campaign::Opening::Island
            || t.intel.directive.operation.cut_off())
}

pub(super) fn active(t: &Turn) -> bool {
    ["specials", "economy", "oil-race"]
        .iter()
        .all(|k| t.policy.knobs.on(k))
        && !t.book.codes_of_kind(Kind::Oil).is_empty()
}

#[derive(Default)]
pub(super) struct Claims {
    running: BTreeMap<Actor, Job>,
    escort: escort::Escort,
    rest: BTreeMap<Cell, u32>,
    spent: BTreeSet<Cell>,
    confirmed: BTreeMap<Cell, u32>,
}

struct Job {
    site: Cell,
    started: u32,
    last_step: u32,
    pos: Cell,
    via: Option<(Cell, u32)>,
    capture: Option<u32>,
    walking: bool,
}

#[derive(Clone, Copy)]
struct Lot {
    site: Cell,
    net: i64,
    door: Cell,
}

impl Lot {
    fn on_home(self, t: &Turn) -> bool {
        t.map.land_reachable(self.door) || t.map.land_reachable(self.site)
    }
}

fn revenue(building: Stats, engineer: Stats, distance: i32, grant: bool) -> i64 {
    if !building.capturable || !engineer.engineer || engineer.speed <= 0 || engineer.price <= 0 {
        return 0;
    }
    let eta = i64::from(distance) * 256 / i64::from(engineer.speed);
    let remaining = (HORIZON - eta).max(0);
    let deposits = remaining
        .checked_div(i64::from(building.frequency))
        .unwrap_or(0);
    let income = deposits * i64::from(building.income);
    let startup = if grant && remaining > 0 {
        building.startup
    } else {
        0
    };
    income + i64::from(startup) - i64::from(engineer.price)
}

// Aim outside the footprint. A visible oil derrick itself is an obstacle,
// and issuing a raw click on it through fog cannot capture it.
pub(super) fn approach(t: &Turn, from: Cell, site: Cell, building: Stats) -> Option<Cell> {
    let (width, height) = building.footprint;
    let island = island(t);
    let mut points = [
        Cell(site.0 - 1, site.1),
        Cell(site.0, site.1 - 1),
        Cell(site.0 + width.clamp(1, 12), site.1),
        Cell(site.0, site.1 + height.clamp(1, 12)),
    ];
    points.sort_by_key(|p| p.d(from));
    points.into_iter().find(|&p| {
        t.map.in_playfield(p)
            && !t.map.obstruction(p)
            && (!t.map.has_terrain()
                // Nobody has looked yet. The map book says that a road leads there.
                || !t.map.atlas.authored() && !t.map.visible(p) && listed(t, site)
                || t.map.walk(p) && (island || t.intel.directive.operation.connected(from, p)))
            && !t.intel.knowledge.avoid(from, p)
    })
}

/// Whether the map book lists this derrick for our start.
fn listed(t: &Turn, site: Cell) -> bool {
    t.policy.knobs.on("oil-page") && t.map.atlas.wells.contains(&site)
}

pub(super) fn danger(t: &Turn, site: Cell, engineer: &Stats) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy
            && e.center().d(site) <= 81
            && (e.stats.hit(engineer).damage > 0 || e.stats.detector)
    }) || t.intel.knowledge.hazards.iter().any(|h| h.contains(site))
}

fn oil_code(t: &Turn) -> String {
    t.book
        .codes_of_kind(Kind::Oil)
        .first()
        .cloned()
        .unwrap_or_else(|| crate::knowledge::OIL_DEFAULT.to_owned())
}

fn prospect(t: &Turn, site: Cell, engineer: Stats, grant: bool, reclaim: bool) -> Option<Lot> {
    let w = t.w;
    let home = w.home;
    let distance = home.d(site).isqrt();
    let visible = w
        .targets
        .values()
        .any(|e| e.pos == site && t.book.kind(e.code) == Kind::Oil && !w.enemy(e.id));
    let max_dist = if t.policy.megawealth() { 128 } else { 96 };
    if !t.map.in_playfield(site)
        || distance > max_dist
        || !reclaim && !visible && t.map.visible(site)
        || w.bases.iter().any(|b| b.pos == site)
        || w.targets.values().any(|e| {
            e.pos == site
                && e.category == "building"
                && w.enemy(e.id)
                && !(reclaim && t.book.kind(e.code) == Kind::Oil)
        })
        || t.intel
            .knowledge
            .contacts
            .iter()
            .any(|c| c.fixed && c.cell == site && !(reclaim && t.book.kind(&c.code) == Kind::Oil))
        || danger(t, site, &engineer)
    {
        return None;
    }
    let controlled = crate::airsea::outing::oil_race(t, site)?;
    let b = t.book.get(&oil_code(t), "building", 0, None);
    let mut net = revenue(b, engineer, distance, grant && visible);
    // Do not budget the startup grant until the neutral owner is visible.
    // A long approach needs recurring revenue even if the grant is gone.
    net -= i64::from(distance) * (if controlled || visible { 2 } else { 5 });
    if net <= 0 {
        return None;
    }
    Some(Lot {
        site,
        net,
        door: approach(t, home, site, b)?,
    })
}

// 陆路招聘还需要本步可见的中立油井和已勘明的入口。
fn hire_site(
    w: &crate::world::World,
    book: &crate::rules::Book,
    site: Cell,
    reachable: bool,
) -> bool {
    reachable
        && w.targets.values().any(|e| {
            if e.pos != site || e.hp == Some(0) || w.enemy(e.id) || book.kind(e.code) != Kind::Oil {
                return false;
            }
            let s = book.get(e.code, "building", 0, None);
            s.capturable && s.frequency > 0 && s.income > 0
        })
}

impl Tactics {
    pub(crate) fn commitments(&self, booked: &mut BTreeSet<Actor>) {
        booked.extend(self.oil.running.keys().chain(self.missions.keys()).copied());
    }
}

impl Claims {
    pub(super) fn resting(&self, p: Cell) -> bool {
        self.rest.contains_key(&p) || self.running.values().any(|r| r.site == p)
    }

    fn advance(&mut self, t: &Turn, a: &mut Activity) -> u32 {
        let now = t.w.frame;
        self.rest.retain(|_, end| now < *end);
        let mut captured = 0;
        self.confirmed.retain(|&p, until| {
            if t.w
                .bases
                .iter()
                .any(|b| t.book.kind(b.code) == Kind::Oil && b.pos == p)
            {
                a.events.push("oil_acquired");
                a.verified += 1;
                captured += 1;
                false
            } else {
                now < *until
            }
        });
        self.running.retain(|id, job| {
            job.walking = false;
            let p = job.site;
            if t.w.bases.iter().any(|b| b.pos == p) || a.occupied.contains(id) {
                return false;
            }
            let Some(u) = t
                .ids
                .get(*id)
                .filter(|u| t.book.has_role(u.code, UnitRole::Engineer))
            else {
                self.rest.insert(p, now.saturating_add(1600));
                return false;
            };
            if job.pos != u.pos {
                job.last_step = now;
                job.pos = u.pos;
            }
            if now.saturating_sub(job.started) > 8000 || now.saturating_sub(job.last_step) > 640 {
                a.events.push("oil_stalled");
                self.rest.insert(p, now.saturating_add(1600));
                return false;
            }
            true
        });
        captured
    }

    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        missions: &BTreeMap<Actor, Mission>,
        out: &mut Plan<'a>,
        lift: Option<crate::airsea::outing::OilLift>,
    ) -> u32 {
        let w = t.w;
        if !active(t) {
            return 0;
        }
        let local = home_oil_opening(t, a);
        let wealth = t.policy.megawealth();
        // Only a pilot actually waiting at the pier can fund a survey.
        // The page gives a destination, never an owner or a capture order.
        let survey = lift.map_or([None, None], |r| {
            [Some(r.goal), r.adjacent]
                .map(|p| p.filter(|site| wealth && t.map.atlas.islets.contains(site)))
        });
        let mut sites: Vec<Cell> = if let Some(site) = local {
            // Do not hand the first engineer to a remote survey. Retain
            // existing trips if the home well has only just been revealed.
            let mut sites = vec![site];
            for job in self.running.values() {
                if job.site != site {
                    sites.push(job.site);
                }
            }
            sites
        } else {
            t.map
                .atlas
                .sites
                .iter()
                .filter(|(k, _)| t.book.kind(k) == Kind::Oil)
                .map(|&(_, p)| p)
                .take(32)
                .collect()
        };
        if t.policy.maritime() {
            sites.extend(survey.into_iter().flatten());
            if wealth || t.map.has_observed_terrain(w.home) {
                for e in w.targets.values() {
                    if !w.enemy(e.id) && t.book.kind(e.code) == Kind::Oil {
                        sites.push(e.pos);
                    }
                }
            }
            sites.sort_unstable();
            sites.dedup();
            if sites.is_empty() && !wealth {
                return 0;
            }
        }
        let captured = self.advance(t, a);
        if sites.is_empty()
            || !wealth && w.frame > 28000 && self.running.is_empty()
            || w.units.len() > 512
            || w.bases.len() > 256
            || t.intel.directive.trade.active()
        {
            self.running.clear();
            return captured;
        }
        let engineer = w
            .units
            .iter()
            .find(|u| t.book.has_role(u.code, UnitRole::Engineer))
            .map(|&u| t.book.profile(u))
            .or_else(|| {
                w.offers.iter().find_map(|q| {
                    let code = text(q, "type");
                    (q["kind"] == "produce" && t.book.has_role(code, UnitRole::Engineer))
                        .then(|| t.book.get(code, "infantry", 0, None))
                })
            });
        // 兵营忙碌时仍可评估已见机会，实际招聘必须另有本步报价。
        let engineer = engineer.or_else(|| {
            if !wealth {
                return None;
            }
            t.book
                .codes_of_role(UnitRole::Engineer)
                .iter()
                .map(|code| t.book.get(code, "infantry", 0, None))
                .find(|s| s.engineer && s.price > 0 && s.speed > 0)
        });
        let Some(stats) = engineer else {
            return captured;
        };
        let mut hireable = BTreeSet::new();
        let mut passage = 0;
        let mut lots = Vec::new();
        for site in sites.into_iter().take(32) {
            if w.bases
                .iter()
                .any(|b| b.pos == site && t.book.kind(b.code) == Kind::Oil)
                || w.targets
                    .values()
                    .any(|e| e.pos == site && t.book.kind(e.code) == Kind::Oil && w.enemy(e.id))
            {
                self.spent.insert(site);
            }
            if self.rest.contains_key(&site)
                || a.assault_sites.contains(&site)
                || missions.values().any(|m| m.destination == site)
            {
                continue;
            }
            // Only the pilot's current vacancy can sponsor a hostile site.
            // Its startup grant has already been spent.
            let reclaim = survey.contains(&Some(site)) && crate::airsea::outing::reclaim(t, site);
            if let Some(lot) = prospect(t, site, stats, !self.spent.contains(&site), reclaim) {
                let path = t.map.has_terrain() || t.map.has_observed_terrain(w.home);
                let live = wealth
                    && !self.confirmed.contains_key(&site)
                    && hire_site(
                        w,
                        t.book,
                        site,
                        path && t.map.walk(lot.door) && t.map.land_reachable(lot.door),
                    );
                if survey.contains(&Some(site)) && !self.confirmed.contains_key(&site) && !live {
                    passage += 1;
                    // Only the pilot can move the hired rider to this island.
                    continue;
                }
                if live {
                    hireable.insert(site);
                }
                // 后期允许重新建立收入，但不重启漫无目标的地图巡查。
                if !wealth
                    || w.frame <= 28000
                    || live
                    || self.running.values().any(|j| j.site == site)
                {
                    lots.push(lot);
                }
            }
        }
        self.running
            .retain(|_, j| lots.iter().any(|l| l.site == j.site));
        if lots.is_empty() && passage == 0 {
            self.escort = Default::default();
            return captured;
        }
        lots.sort_by_key(|l| (std::cmp::Reverse(l.net), l.site.d(w.home), l.site));
        let island = island(t);
        // Count the jobs a new hire could actually reach. A pilot can ask
        // for one more man for the current trip, even without a working port.
        let jobs = if wealth {
            hireable.len().max(passage)
        } else if island {
            lots.iter()
                .filter(|l| l.on_home(t) || Some(l.site) == lift.map(|r| r.goal))
                .count()
        } else {
            lots.len()
        };
        // The first visible well can itself bootstrap an income. Never
        // finance a blind survey this way.
        let econ_ready = w.count_codes(t.book.codes_of_kind(Kind::Refinery)) > 0
            || wealth
            || local.is_some()
                && w.count_codes(t.book.codes_of_role(UnitRole::Engineer)) == 0
                && lots.iter().any(|lot| Some(lot.site) == local);
        if (wealth || w.frame <= 28000)
            && a.forward.is_none()
            && w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 0
            && econ_ready
            && a.rear_alarm.is_none()
        {
            a.assessment.oil_jobs = jobs.min(LIMIT);
        }
        for (&id, &u) in &t.ids.units {
            if !t.book.has_role(u.code, UnitRole::Engineer)
                || !t.book.profile(u).engineer
                || a.occupied.contains(&id)
                || missions.contains_key(&id)
                || a.deploying.blocks(u.pos, 25)
                || a.forward.is_some() && !self.running.contains_key(&id)
            {
                continue;
            }
            if !self.running.contains_key(&id)
                && (local.is_some() && u.pos.d(w.home) > 12 * 12
                    || self.running.len() >= LIMIT
                    || !wealth && w.frame > 28000
                    || w.actions(u).any(|q| {
                        q["kind"] == "capture"
                            && w.targets.get(text(q, "target")).is_some_and(|e| {
                                w.enemy(e.id)
                                    && matches!(t.book.kind(e.code), Kind::ConYard | Kind::Factory)
                                    && e.pos.d(u.pos) <= 25
                            })
                    }))
            {
                continue;
            }
            let eng_on_home = t.map.land_reachable(u.pos);
            let live_terrain = t.policy.maritime()
                && t.map.has_observed_terrain(w.home)
                && t.map.land_reachable(w.home);
            let choose = lots
                .iter()
                .filter(|l| {
                    !self
                        .running
                        .iter()
                        .any(|(other, j)| *other != id && j.site == l.site)
                })
                .filter(|l| {
                    let site_on_home = l.on_home(t);
                    if island {
                        if eng_on_home {
                            site_on_home
                        } else {
                            !site_on_home && u.pos.d(l.site) <= 32 * 32
                        }
                    } else {
                        !(live_terrain && eng_on_home && !site_on_home)
                    }
                })
                .filter(|l| !t.intel.knowledge.avoid(u.pos, l.door))
                .min_by_key(|l| {
                    (
                        self.running.get(&id).is_none_or(|j| j.site != l.site),
                        wealth && !hireable.contains(&l.site),
                        -l.net + 5 * i64::from(l.site.d(u.pos).isqrt()),
                        l.site,
                    )
                });
            let Some(&lot) = choose else { continue };
            let site = lot.site;
            let capture = w.actions(u).find(|q| {
                q["kind"] == "capture"
                    && w.targets.get(text(q, "target")).is_some_and(|e| {
                        !w.enemy(e.id) && t.book.kind(e.code) == Kind::Oil && e.pos == site
                    })
            });
            if capture.is_none() && (!u.can("march") || !w.view["exploredTerrain"].is_array()) {
                continue;
            }
            if self.running.get(&id).is_none_or(|j| j.site != site) {
                self.running.insert(
                    id,
                    Job {
                        site,
                        started: w.frame,
                        last_step: w.frame,
                        pos: u.pos,
                        via: None,
                        capture: None,
                        walking: false,
                    },
                );
                a.events.push("oil_survey");
                a.opportunities += 1;
            }
            let job = self.running.get_mut(&id).unwrap();
            a.occupied.insert(id);
            a.assault_sites.insert(site);
            if job.capture.is_some_and(|f| w.frame.saturating_sub(f) < 256) {
                continue;
            }
            if let Some(q) = capture {
                out.push((238, Offered(q)));
                a.events.push("oil_capture");
            } else if u.pos != lot.door
                && job.via.is_none_or(|(p, at)| {
                    p == u.pos || w.frame.saturating_sub(job.last_step.max(at)) >= 160
                })
            {
                // The command pathfinder can search beyond a local A* prefix.
                // Keep its accepted destination until new danger or a stall.
                if job.via.is_none()
                    && t.policy.knobs.on("direct-approach")
                    && !danger(t, u.pos, &stats)
                    && t.intel.directive.operation.connected(u.pos, lot.door)
                {
                    a.direct_legs.insert(id, lot.door);
                }
                out.push((WALK, Route(u, lot.door, false)));
                job.walking = true;
                a.events.push("oil_route");
            }
        }
        self.escort.plan(t, a, out, &lots, &self.running);
        captured
    }
    pub(super) fn submitted(&mut self, t: &Turn, sent: &[String], dispatch: &Dispatch) {
        self.escort.submitted(t, dispatch);
        for (&id, j) in &mut self.running {
            if j.walking
                && let Some(Issued::March(p, false)) = dispatch.get(&id)
            {
                j.via = Some((*p, t.w.frame));
            }
            if let Some(u) = t.ids.get(id)
                && t.w.actions(u).any(|q| {
                    q["kind"] == "capture"
                        && sent.iter().any(|o| q["id"] == *o)
                        && t.w
                            .targets
                            .get(text(q, "target"))
                            .is_some_and(|e| e.pos == j.site && t.book.kind(e.code) == Kind::Oil)
                })
            {
                j.capture = Some(t.w.frame);
                self.confirmed.insert(j.site, t.w.frame.saturating_add(512));
            }
        }
    }
}

#[cfg(test)]
mod tests;
