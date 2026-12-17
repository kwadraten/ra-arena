//! Price strategic projects from this seat's actual queues. Long-run
//! scenarios remain priors; only an offered root can request production.
use crate::{
    combat::Turn,
    economy::*,
    investment::Investment,
    macro_budget::Outlook,
    memory::Strategy,
    params::P,
    production::Production,
    strategic::{SUPER, point, price, threat},
    world::*,
};
use ares_strategy::outlook::{self, Goal, Input, PERIOD, Plan, Project};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Decision {
    pub goal: Option<Goal>,
    pub order: Option<&'static str>,
    pub post: Option<Cell>,
    pub report: Option<Plan>,
    pub pressure: i32,
    pub changed: bool,
    pub stalled: bool,
    pub weights: [u8; 3],
    pub field: i32,
    pub completed: bool,
    pub failed: bool,
    pub tracked: Option<&'static str>,
    pub admission: bool,
    pub allocation: ares_strategy::director::StrategicAllocation,
    pub director_input: ares_strategy::director::DirectorInput,
    pub propensity: f64,
    pub reaction: ares_strategy::reactions::ReactionReport,
    pub pomcp: ares_strategy::pomcp::PomcpPlan,
}

impl Default for Decision {
    fn default() -> Self {
        Self {
            goal: None,
            order: None,
            post: None,
            report: None,
            pressure: 0,
            changed: false,
            stalled: false,
            weights: [0; 3],
            field: 0,
            completed: false,
            failed: false,
            tracked: None,
            admission: false,
            allocation: Default::default(),
            director_input: Default::default(),
            propensity: 1.0,
            reaction: Default::default(),
            pomcp: Default::default(),
        }
    }
}
impl Decision {
    pub fn diagnostic(&self, submitted: Option<&str>) -> Option<Value> {
        let Some(plan) = self.report.as_ref() else {
            return (self.completed || self.failed || self.admission).then(||json!({"trackedProject":self.tracked,"observedDelivery":self.completed,"proposalLapsed":self.failed,"queueObserved":self.admission}));
        };
        Some(
            json!({"goal":format!("{:?}",plan.best.maneuvers[0]),"maneuvers":plan.best.maneuvers.map(|p|format!("{p:?}")),"path":plan.best.path.map(|p|format!("{p:?}")),
          "weights":self.weights,"nodes":plan.nodes,"pruned":plan.pruned,"proposedProject":self.order,"submittedProject":submitted,"trackedProject":self.tracked,"queueObserved":self.admission,
          "post":self.post.map(|p|[p.0,p.1]),"changed":self.changed,"stalled":self.stalled,
          "pressure":self.pressure,"field":self.field,"observedDelivery":self.completed,"proposalLapsed":self.failed,
          "directorPosture":format!("{:?}",self.allocation.posture),
          "reactionPloy":format!("{:?}",self.reaction.recommended_ploy),
          "evpi":self.reaction.evpi,
          "pomcpRoot":format!("{:?}",self.pomcp.best_root),
          "pomcpSims":self.pomcp.simulations,
          "candidates":plan.roots.iter().map(|r|json!([format!("{:?}",r.path[0]),r.value,r.low,r.outcomes,format!("{:?}",r.maneuvers[0])])).collect::<Vec<_>>()}),
        )
    }
}
struct Request {
    code: &'static str,
    frame: u32,
    accepted: bool,
}
#[derive(Default)]
pub struct Planner {
    active: Option<Goal>,
    since: u32,
    focus: Option<Cell>,
    distance: i32,
    progress: u32,
    request: Option<Request>,
    avoid: Option<(&'static str, u32)>,
    pomcp: ares_strategy::pomcp::RollingPlanner,
    last_allocation: ares_strategy::director::StrategicAllocation,
    last_reaction: ares_strategy::reactions::ReactionReport,
    last_pomcp: ares_strategy::pomcp::PomcpPlan,
}
fn cap(x: i64) -> i32 {
    x.clamp(0, 1_000_000) as i32
}
fn quote(t: &Turn, p: &Production, code: &str, cat: &str) -> Option<Project> {
    if !p.can_request(cat)
        || !t
            .w
            .offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == code && a["category"] == cat)
    {
        return None;
    }
    let cost = p.quote(t, code, cat)?;
    let item = t.book.get(code, cat, 0, None);
    let period = p.period(t, code, cat, 0);
    if !(1..=50000).contains(&cost)
        || period == 0
        || cat == "building"
            && item.power < 0
            && t.w.surplus.is_none_or(|power| power + item.power < 0)
    {
        return None;
    }
    let build = (period * 54) as i32
        + if cat == "building" {
            t.book.builds.max(0)
        } else {
            0
        };
    if build > 3 * PERIOD {
        return None;
    }
    Some(Project {
        cost,
        build,
        ..Default::default()
    })
}
// Search only projects with a public root offer. A forecast of what
// becomes possible does not put any unit into the production queue.
const COUNTERS: &[&str] = &[
    "FV", "JUMPJET", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC", "TELE", "MIND", "DISK", "ZEP",
    "SCHP", "DESO", "DTRUCK", "V3", "BFRT", "CARRIER", "DRED",
];

fn match_confidence(t: &Turn, code: &str) -> i32 {
    let unit = t.book.get(code, "", 0, None);
    if !unit.cost_known || !unit.body_known || unit.price <= 0 {
        return 0;
    }
    let works = |d: &crate::rules::Stats| {
        d.body_known && (unit.hit(d).damage > 0 || unit.can_control(d) || unit.channel(d).is_some())
    };
    if t.intel.targets.iter().any(|d| d.enemy && works(&d.stats)) {
        return 100;
    }
    if !t.policy.knobs.on("tech-path") {
        return 0;
    }
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| {
            c.health > 0
                && (45..100).contains(&c.quality)
                && t.w
                    .frame
                    .checked_sub(c.seen)
                    .is_some_and(|age| age <= if c.fixed { 2400 } else { 640 })
        })
        .take(64)
        .filter(|c| works(&t.book.get(&c.code, &c.category, 0, None)))
        .map(|c| c.quality.min(80))
        .max()
        .unwrap_or(0)
}

fn preview(t: &Turn, root: &str, mut q: Project, need: bool) -> Option<Project> {
    let seat = list(t.w.view, "players")
        .iter()
        .find(|v| v["own"] == true)
        .map_or("", |v| text(v, "country"));
    let mut owned =
        t.w.bases
            .iter()
            .chain(t.w.units.iter().filter(|u| u.code == "SMIN"))
            .map(|u| u.code)
            .collect::<Vec<_>>();
    owned.sort_unstable();
    owned.dedup();
    let potential = |current: &[&str], addon: &str| {
        COUNTERS
            .iter()
            .filter(|k| t.book.opens(k, addon, current, seat))
            .map(|k| match_confidence(t, k))
            .max()
            .unwrap_or(0)
    };
    let base = if need { 250 } else { 105 };
    let direct = potential(&owned, root);
    if direct > 0 {
        q.counter = base * direct / 100;
        return Some(q);
    }
    if !RADAR.contains(&root) {
        return None;
    }
    // A radar can be an intermediate condition for the laboratory.
    // Price both structures and their time and power; issue only the radar.
    let next = LAB
        .iter()
        .filter(|lab| t.book.opens(lab, root, &owned, seat))
        .copied()
        .collect::<Vec<_>>();
    owned.push(root);
    next.into_iter()
        .filter_map(|lab| {
            let spec = t.book.get(lab, "building", 0, None);
            let power = t.book.get(root, "building", 0, None).power + spec.power;
            if !spec.cost_known
                || spec.price <= 0
                || power < 0 && t.w.surplus.is_none_or(|now| now + power < 0)
            {
                return None;
            }
            let confidence = potential(&owned, lab);
            if confidence == 0 {
                return None;
            }
            let cost = q.cost.checked_add(spec.price)?;
            let build = q
                .build
                .checked_add(t.book.duration(spec, t.w.count(YARD))?)?
                .checked_add(t.book.builds.max(0))?;
            if cost > 50000 || build > 3 * PERIOD {
                return None;
            }
            Some(Project {
                counter: base * confidence * 3 / 400,
                cost,
                build,
                ..q
            })
        })
        .max_by_key(|v| (v.counter, -v.cost, -v.build))
}

#[derive(Default)]
struct Projects {
    items: [Option<Project>; 3],
    codes: [Option<&'static str>; 3],
    capacity: i32,
}
impl Projects {
    fn from(t: &Turn, m: &Investment, b: &Outlook, p: &Production) -> Self {
        let mut x = Self::default();
        let w = t.w;
        let Some(family) = YARD.iter().position(|&y| w.count(&[y]) > 0) else {
            return x;
        };
        let vehicle = ["MTNK", "HTNK", "LTNK"][family];
        let unit = t.book.get(vehicle, "vehicle", 0, None);
        let price = if unit.cost_known {
            unit.price.clamp(0, 100000)
        } else {
            0
        };
        let capacity = |extra| {
            let period = p.period(t, vehicle, "vehicle", extra) as i32;
            if period > 0 {
                (price * PERIOD / (period * 54)).min(50000)
            } else {
                0
            }
        };
        x.capacity = capacity(0);
        if m.selling || m.destination.is_some() || m.imminent || !t.policy.knobs.on("economy") {
            return x;
        }
        // Amount still outside our present docks. No incremental claim for
        // sending more miners to a field already counted as exhausted.
        let deposits = b.claim.saturating_sub(b.local).max(0);
        let far = m.next_field.or(b.support);
        let remaining = far
            .and_then(|q| m.remaining(q))
            .is_none_or(|(n, _, _)| n >= 8);
        if w.count(REFINERY) > 0 && w.count(FACTORY) > 0 && m.active > 0 && b.claim > 0 {
            let refinery = REFINERY[family];
            let worker = MINER[family];
            let resource = if m.active < b.workers.min(m.desired) && family != 2 {
                quote(t, p, worker, "vehicle").map(|mut z| {
                    z.queue_cost = (x.capacity * z.build.min(PERIOD) / PERIOD).min(50000);
                    (worker, z)
                })
            } else {
                None
            };
            if let Some((code, mut project)) = resource.or_else(|| {
                (m.extension_gain > 0
                    && remaining
                    && far.is_some()
                    && w.count(REFINERY) < 5
                    && t.policy.knobs.on("expansion")
                    && m.stretch.is_some())
                .then(|| quote(t, p, refinery, "building").map(|z| (refinery, z)))
                .flatten()
            }) {
                let flow = ((b.income - b.oils).max(0) * i64::from(PERIOD)
                    / 3600
                    / (m.active.max(1) as i64))
                    .min(4500);
                let is_ref = code == refinery;
                if is_ref {
                    project.extra_stock = cap(deposits.min(25000));
                    project.exposure = far
                        .and_then(|q| t.intel.directive.position.ratings.get(&q))
                        .map_or(120, |s| (100 - s.rating.share) * 4 + s.rating.exposure * 2);
                }
                let gain = if is_ref {
                    (m.extension_gain + i64::from(project.cost)).max(0) / 4
                } else {
                    flow
                };
                project.extra_income = cap(gain.min(flow.max(400)).min(4500));
                if project.extra_income > 0 {
                    x.items[0] = Some(project);
                    x.codes[0] = Some(code);
                }
            }
        }
        if w.count(FACTORY) > 0
            && w.count(FACTORY) < 6
            && (m.capital() == 0 || w.cash.unwrap_or(0) >= m.capital() + 6500)
            && let Some(mut q) = quote(t, p, FACTORY[family], "building")
        {
            q.extra_capacity = (capacity(1) - x.capacity).max(0);
            if q.extra_capacity > 0 {
                x.items[1] = Some(q);
                x.codes[1] = Some(FACTORY[family]);
            }
        }
        let counter = t.intel.directive.counter;
        let siege = t.policy.knobs.on("siege-shift")
            && (t.intel.directive.operation.siege_pressure()
                || t.intel
                    .targets
                    .iter()
                    .filter(|e| e.enemy && e.stats.building && e.stats.primary.base > 0)
                    .count()
                    >= 2);
        let need = matches!(
            counter,
            Strategy::Air | Strategy::Superweapon | Strategy::MassArmor | Strategy::Technology
        ) || siege;
        if w.count(FACTORY) > 0 && (need || t.intel.directive.core >= 3) {
            let choices = if w.count(RADAR) == 0 {
                RADAR
            } else if w.count(LAB) == 0 {
                LAB
            } else {
                &[]
            };
            for &code in choices {
                let Some(mut q) = quote(t, p, code, "building") else {
                    continue;
                };
                if t.policy.knobs.on("tech-path") {
                    if let Some(project) = preview(t, code, q, need) {
                        x.items[2] = Some(project);
                        x.codes[2] = Some(code);
                        break;
                    }
                    continue;
                }
                // Only value a compatible counter when the rules actually
                // contain a path to it and observed targets can be affected.
                let unlocked = [
                    "FV", "JUMPJET", "HARV", "BEAG", "ORCA", "YTNK", "MGTK", "SREF", "APOC",
                    "TELE", "MIND", "DISK", "ZEP", "DTRUCK", "V3", "BFRT", "CARRIER", "DRED",
                ]
                .into_iter()
                .filter(|k| t.book.requires(k, code))
                .any(|k| {
                    let s = t.book.get(k, "", 0, None);
                    s.cost_known
                        && s.body_known
                        && t.intel.targets.iter().any(|d| {
                            d.enemy
                                && (s.hit(&d.stats).damage > 0
                                    || s.can_control(&d.stats)
                                    || s.channel(&d.stats).is_some())
                        })
                });
                if !unlocked {
                    continue;
                }
                q.counter = if need { 250 } else { 105 };
                x.items[2] = Some(q);
                x.codes[2] = Some(code);
                break;
            }
        }
        x
    }
}

// Replacement exposure and available matchups are different measurements.
// Losing sight of a vulnerable target must never look like losing our controller.
pub fn field(t: &Turn) -> i32 {
    let mut total = 0i64;
    let known = t
        .intel
        .targets
        .iter()
        .filter(|x| x.enemy && x.stats.body_known)
        .take(48)
        .collect::<Vec<_>>();
    let screen = t.w.count(TANK);
    for &u in
        t.w.units
            .iter()
            .filter(|u| crate::combat::combatant(u.code))
            .take(384)
    {
        let links = &t.intel.knowledge.links;
        if !links.reversible_cells.is_empty()
            && links.reversible_cells.contains(&(u.pos, u.code.to_owned()))
        {
            continue;
        }
        let s = t.book.profile(u);
        if !s.cost_known {
            continue;
        }
        let cost = i64::from(price(s).min(100000)) * i64::from(u.hp.unwrap_or(100)) / 100;
        let worth = if s.control_slots > 0 {
            let held = links
                .held
                .get(&crate::psychic::Host::Unit(t.ids.id(u)))
                .copied()
                .unwrap_or(0);
            if held > 0 {
                85
            } else if screen == 0 {
                15
            } else if known.iter().any(|e| s.can_control(&e.stats)) {
                75
            } else {
                25
            }
        } else if s.primary.spawner {
            let child = t
                .book
                .child_type(u.code)
                .map(|id| t.book.get(id, "aircraft", 0, None));
            if known.iter().any(|e| {
                e.stats.building
                    && t.book.sortie(u.code, &s, &e.stats).is_some()
                    && !known.iter().any(|aa| {
                        aa.center().d(e.center()) <= 144
                            && child.is_some_and(|c| aa.stats.hit(&c).damage > 0)
                    })
            }) {
                55
            } else {
                10
            }
        } else if threat(s) > 0 {
            if known.is_empty() || known.iter().any(|e| s.hit(&e.stats).damage > 0) {
                100
            } else {
                40
            }
        } else if known
            .iter()
            .any(|e| s.can_parasite(&e.stats) || s.channel(&e.stats).is_some())
        {
            50
        } else {
            0
        };
        total += cost * worth / 100;
    }
    cap(total)
}
impl Planner {
    pub fn last_allocation(&self) -> &ares_strategy::director::StrategicAllocation {
        &self.last_allocation
    }

    pub fn last_reaction(&self) -> &ares_strategy::reactions::ReactionReport {
        &self.last_reaction
    }

    pub fn last_pomcp(&self) -> &ares_strategy::pomcp::PomcpPlan {
        &self.last_pomcp
    }

    fn reconcile(
        &mut self,
        now: u32,
        production: &Production,
    ) -> (Option<&'static str>, bool, bool, bool) {
        let Some(r) = self.request.as_mut() else {
            return (None, false, false, false);
        };
        let code = r.code;
        let admitted = !r.accepted && production.accepted_at(code, r.frame);
        r.accepted |= admitted;
        let outcome = production.receipt(code, r.frame);
        let failed = outcome == Some(false)
            || (outcome.is_none() && !production.submitted_at(code, r.frame));
        if outcome.is_some() || failed {
            self.request = None;
            if failed {
                self.avoid = Some((code, now.saturating_add(512)));
            }
        }
        (Some(code), admitted, outcome == Some(true), failed)
    }
    pub fn submitted(&mut self, t: &Turn, production: &Production) -> Option<&'static str> {
        let code = t.intel.directive.development.order?;
        if self.request.is_some() || !production.submitted_at(code, t.w.frame) {
            return None;
        }
        self.request = Some(Request {
            code,
            frame: t.w.frame,
            accepted: false,
        });
        Some(code)
    }
    fn stalled(&mut self, t: &Turn, focus: Option<Cell>) -> bool {
        let now = t.w.frame;
        let Some(p) = focus else {
            self.focus = None;
            return false;
        };
        let distance =
            t.w.units
                .iter()
                .filter(|u| TANK.contains(&u.code))
                .map(|u| p.d(u.pos).isqrt())
                .min()
                .unwrap_or(999);
        if self.focus.is_none_or(|q| q.d(p) > 64) || distance + 3 <= self.distance || distance <= 10
        {
            self.progress = now;
            self.distance = distance;
            self.focus = Some(p);
        }
        now.saturating_sub(self.progress) >= 960
            && matches!(self.active, Some(Goal::Attack | Goal::Contain))
    }

    pub fn choose(
        &mut self,
        t: &Turn,
        market: &Investment,
        b: &Outlook,
        production: &Production,
    ) -> Decision {
        let d = &t.intel.directive;
        let w = t.w;
        let flags = t.policy.knobs;
        let (tracked, admission, completed, failed) = self.reconcile(w.frame, production);
        let feedback = Decision {
            tracked,
            admission,
            completed,
            failed,
            ..Default::default()
        };
        if !flags.on("strategy-search")
            || !flags.on("development")
            || t.book.registered.is_empty()
            || d.trade.active()
            || w.count(FACTORY) == 0
            || w.count(YARD) == 0
            || w.count(REFINERY) == 0
            || market.selling
        {
            self.active = None;
            self.last_allocation = Default::default();
            self.last_reaction = Default::default();
            self.last_pomcp = Default::default();
            return feedback;
        }
        let mut projects = Projects::from(t, market, b, production);
        for (i, code) in projects.codes.iter().enumerate() {
            if self.request.is_some()
                || self
                    .avoid
                    .is_some_and(|(c, until)| w.frame < until && Some(c) == *code)
            {
                projects.items[i] = None;
            }
        }
        let contacts = &t.intel.knowledge;
        let owner = d.objective.and_then(|q| {
            t.intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.stats.building && e.center().d(q) <= 400)
                .min_by_key(|e| e.center().d(q))
                .map(|e| text(e.object.raw, "owner"))
        });
        let pro = owner
            .and_then(|key| contacts.enemies.get(key))
            .or_else(|| contacts.primary());
        let mut a = Input::default();
        let budget = production.forecast(t, PERIOD as u32);
        a.cash = cap(i64::from(w.cash.unwrap_or(0)) - i64::from(budget.committed));
        a.stock = if b.claim > 0 {
            cap(b.local.min(b.claim))
        } else {
            cap(i64::from(budget.income) * 3)
        };
        a.mining = if b.claim > 0 {
            cap((b.income - b.oils).max(0) / 3)
        } else {
            cap(i64::from(budget.income))
        };
        a.recurring = cap(b.oils / 3);
        a.capacity = projects.capacity;
        a.field = if flags.on("exchange") {
            field(t)
        } else {
            cap(d.field)
        };
        a.pressure = cap(d.local_pressure);
        a.enemy_field = cap(pro.map_or(0, |p| p.field)).max(a.pressure);
        if flags.on("bayesian-intel")
            && let Some(p) = pro
            && !p.belief.hypotheses.is_empty()
        {
            a.enemy_reserve = cap(p.belief.expected_hidden_army + p.hidden / 4);
            a.enemy_capacity = cap(p.belief.expected_capacity900.max(p.production900));
            a.enemy_income = cap(p.belief.expected_income900.max(p.income900));
        } else {
            a.enemy_reserve = cap(pro.map_or(0, |p| p.plausible_reserve + p.hidden / 4));
            a.enemy_capacity = cap(pro.map_or(0, |p| p.production900 * 4 / 3));
            a.enemy_income = cap(pro.map_or(0, |p| p.income900 * 4 / 3));
        }
        a.third_party = cap(contacts
            .enemies
            .values()
            .map(|p| p.field)
            .sum::<i64>()
            .saturating_sub(i64::from(a.enemy_field))
            / 5);
        let goal = d.objective;
        let operation = &d.operation;
        let fronts = operation
            .sector
            .or(b.frontier)
            .or(b.blockade)
            .or(market.next_field);
        let mut visible = false;
        if let Some(pos) = goal {
            for e in t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && e.center().d(pos) <= 400)
            {
                if !e.stats.building || owner.is_some_and(|k| k != text(e.object.raw, "owner")) {
                    continue;
                }
                visible = true;
                a.target_value = (a.target_value + e.value.clamp(0, 6000)).min(30000);
                if threat(e.stats) > 0 || e.stats.control_slots > 0 {
                    a.enemy_guard += price(e.stats).min(5000);
                }
                if SUPER.contains(&e.object.code) {
                    a.urgency = 3000;
                }
            }
            a.enemy_guard = a.enemy_guard.min(100000);
            let mut times = w
                .units
                .iter()
                .filter(|o| TANK.contains(&o.code))
                .map(|&o| {
                    let s = t.book.profile(o);
                    (point(o.pos).distance(point(pos)) - s.primary.range).max(0) / s.speed.max(1)
                })
                .collect::<Vec<_>>();
            times.sort_unstable();
            a.travel = times
                .get(times.len() / 2)
                .copied()
                .unwrap_or(1600)
                .min(3600);
            a.relief = (a.enemy_capacity * a.travel.min(PERIOD) / PERIOD).min(100000);
            a.can_attack = (operation.required == 0 || operation.ready || operation.assault)
                && visible
                && a.target_value > 0
                && d.core >= 2
                && a.travel < PERIOD * 2
                && flags.on("fronts");
        }
        let reference = if b.unit_price > 0 { b.unit_price } else { 900 };
        a.escort = cap(i64::from(reference.clamp(200, 2500)) * operation.committed.min(24) as i64);
        a.control_travel = fronts.and_then(|q| {
            w.units
                .iter()
                .filter(|u| TANK.contains(&u.code))
                .map(|&u| {
                    let speed = t.book.profile(u).speed.max(1);
                    point(u.pos).distance(point(q)) / speed
                })
                .min()
        });
        a.contest = fronts.map_or(0, |q| {
            let supply = t.map.atlas.bales(q).map_or(2200, |(ore, gems)| {
                cap(i64::from(ore) * i64::from(t.book.ore)
                    + i64::from(gems) * i64::from(t.book.gems))
            });
            cap(d.position.control(q, i64::from(supply.min(8000)))).min(11000)
        });
        a.can_contain = a.contest > 0
            && d.core >= 3
            && flags.on("fronts")
            && flags.on("containment")
            && fronts.is_some_and(|p| w.home.d(p) > 144);
        a.protected = cap(w
            .bases
            .iter()
            .filter(|b| b.pos.d(w.home) < 256)
            .map(|&b| t.book.profile(b))
            .filter(|s| {
                (!s.powered || w.surplus.is_some_and(|p| p >= 0))
                    && (threat(*s) > 0 || s.control_slots > 0)
            })
            .map(|s| i64::from(price(s)))
            .sum());
        a.projects = projects.items;
        a.prior = self.active;
        a.switch_cost = if w.frame.saturating_sub(self.since) < 320 {
            220
        } else {
            40
        };
        a.stalled = self.stalled(t, goal) || budget.stalled > 0 || d.losses > d.field.max(1000) / 2;
        a.weights = if flags.on("bayesian-intel")
            && let Some(p) = pro
            && !p.belief.hypotheses.is_empty()
        {
            p.belief.world_weights
        } else {
            match d.counter {
                Strategy::Rush | Strategy::MassArmor => [2, 7, 2],
                Strategy::Air => [3, 5, 2],
                Strategy::Expansion | Strategy::Technology | Strategy::Superweapon => [3, 2, 6],
                Strategy::Unknown => [4, 3, 3],
            }
        };
        if market.imminent {
            a.weights[1] = 10;
        }
        if flags.on("timing-windows") && d.operation.timing.urgency_bps > 0 {
            a.urgency = a
                .urgency
                .max((i64::from(d.operation.timing.urgency_bps) / 3).min(4000) as i32);
        }
        let Some(report) = outlook::plan(&a) else {
            self.last_allocation = Default::default();
            self.last_reaction = Default::default();
            self.last_pomcp = Default::default();
            return Decision::default();
        };
        let cvar_risk = t.policy.knobs.get(P::ReactionsCvarRiskPct) as u32 * 100;
        let timing_cap = t.policy.knobs.get(P::TimingGateDiscountCapPct) as u32 * 100;
        let aggression_scale = i64::from(t.policy.knobs.get(P::DirectorAggressionPct));
        let weights = director_weights(&t.policy.knobs);
        let mut timing_for_director = operation.timing.clone();
        timing_for_director.gate_discount_bps =
            timing_for_director.gate_discount_bps.min(timing_cap);
        let (allocation, propensity, director_input) = if flags.on("macro-director") {
            use ares_strategy::director::{
                CampaignProposal, DirectorInput, EconomyProposal, decide_with_exploration,
            };
            let expand_proj = projects.items[0];
            let tech_proj = projects.items[2];
            let home_threat = i64::from(a.pressure) + i64::from(a.enemy_reserve) / 3;
            let home_defense = i64::from(a.protected) + i64::from(a.field) / 2;
            let director_input = DirectorInput {
                frame: w.frame,
                campaign: CampaignProposal {
                    can_attack: a.can_attack,
                    can_harass: a.can_contain,
                    can_base_trade: a.can_attack && a.target_value > 0,
                    required_force: i64::from(operation.gate()),
                    available_force: i64::from(a.field) * aggression_scale / 100,
                    home_threat,
                    home_defense,
                    target_value: i64::from(a.target_value) * aggression_scale / 100,
                    travel_frames: a.travel.max(0) as u32,
                },
                economy: EconomyProposal {
                    can_expand: expand_proj.is_some(),
                    expand_cost: expand_proj.map_or(0, |p| p.cost),
                    expand_income_gain: expand_proj.map_or(0, |p| i64::from(p.extra_income)),
                    can_develop_tech: tech_proj.is_some(),
                    tech_cost: tech_proj.map_or(0, |p| p.cost),
                    tech_counter_gain: tech_proj.map_or(0, |p| i64::from(p.counter) * 10),
                    free_cash: a.cash.max(0),
                },
                belief: pro.map(|p| p.belief.clone()).unwrap_or_default(),
                prediction: operation.prediction,
                timing: timing_for_director,
            };
            let (alloc, prop) = decide_with_exploration(
                &director_input,
                &weights,
                t.policy.director_tau,
                t.policy.director_seed,
            );
            (alloc, prop, director_input)
        } else {
            (Default::default(), 1.0, Default::default())
        };
        let reaction = if flags.on("reaction-evpi") {
            use ares_strategy::reactions::{ReconCandidate, ReconTargetKind, analyze};
            let belief = pro.map(|p| &p.belief).cloned().unwrap_or_default();
            let enemy_knows_push = t
                .intel
                .knowledge
                .contacts
                .iter()
                .any(|c| c.quality == 100 && !c.fixed && c.cell.d(w.rally) <= 400);
            let enemy_army_far = a.travel > 300 && a.pressure == 0;
            let candidates = [
                ReconCandidate {
                    kind: ReconTargetKind::TechSite,
                    scout_cost: 200,
                    survival_prob_bps: 6_500,
                    info_gain_bps: 6_000,
                },
                ReconCandidate {
                    kind: ReconTargetKind::ExpansionSite,
                    scout_cost: 200,
                    survival_prob_bps: 7_500,
                    info_gain_bps: 5_000,
                },
                ReconCandidate {
                    kind: ReconTargetKind::ApproachLane,
                    scout_cost: 200,
                    survival_prob_bps: 8_000,
                    info_gain_bps: 4_000,
                },
            ];
            let mut rep = analyze(
                allocation.posture,
                &belief,
                enemy_knows_push,
                enemy_army_far,
                &candidates,
            );
            rep.cvar_penalty =
                ares_strategy::reactions::cvar_tail_penalty(allocation.posture, &belief, cvar_risk);
            rep
        } else {
            Default::default()
        };
        let pomcp = if flags.on("strategic-pomcp") {
            use ares_strategy::pomcp::{EventTrigger, SearchInput};
            let trigger = if a.pressure > 0 {
                EventTrigger::BaseUnderAttack
            } else if a.stalled {
                EventTrigger::MajorBattleLoss
            } else if operation.timing.urgency_bps >= 7_000 {
                EventTrigger::WindowOpened
            } else if pro.is_some_and(|p| p.observed_labs > 0) {
                EventTrigger::NewEnemyTech
            } else {
                EventTrigger::None
            };
            let belief = pro.map(|p| &p.belief).cloned().unwrap_or_default();
            self.pomcp.search(
                &SearchInput {
                    frame: w.frame,
                    seed: 0xA2E5_0001,
                    simulations: 64,
                    own_field: i64::from(a.field),
                    own_cash: a.cash,
                    own_income900: i64::from(a.mining) * 3,
                    enemy_field: i64::from(a.enemy_field),
                    home_threat: i64::from(a.pressure),
                    urgency_bps: operation.timing.urgency_bps,
                    trigger,
                },
                &belief,
            )
        } else {
            Default::default()
        };
        let goal = report.best.maneuvers[0];
        let changed = self.active != Some(goal);
        if changed {
            self.since = w.frame;
            self.active = Some(goal);
        }
        let order = match report.best.path[0] {
            Goal::Expand => projects.codes[0],
            Goal::Industry => projects.codes[1],
            Goal::Technology => projects.codes[2],
            _ => None,
        };
        self.last_allocation = if flags.on("macro-director") {
            allocation.clone()
        } else {
            Default::default()
        };
        self.last_reaction = if flags.on("reaction-evpi") {
            reaction.clone()
        } else {
            Default::default()
        };
        self.last_pomcp = if flags.on("strategic-pomcp") {
            pomcp.clone()
        } else {
            Default::default()
        };
        Decision {
            goal: Some(goal),
            order,
            post: fronts,
            report: Some(report),
            pressure: a.pressure,
            changed,
            stalled: a.stalled,
            weights: a.weights,
            field: a.field,
            allocation,
            director_input,
            propensity,
            reaction,
            pomcp,
            ..feedback
        }
    }
}

/// Registry values become the strategy crate's plain weight struct; the
/// strategy crate stays free of any cli dependency.
fn director_weights(k: &crate::options::Overrides) -> ares_strategy::director::Weights {
    use ares_strategy::director::Weights;
    let v = |p: P| i64::from(k.get(p));
    Weights {
        attack_odds_pivot_bps: v(P::DirectorAttackOddsPivotBps),
        attack_odds_n60: v(P::DirectorAttackOddsN60),
        attack_target_n60: v(P::DirectorAttackTargetN60),
        attack_target_cap: v(P::DirectorAttackTargetCap),
        attack_urgency_n60: v(P::DirectorAttackUrgencyN60),
        attack_wait_cost_n60: v(P::DirectorAttackWaitCostN60),
        attack_home_gap_n60: v(P::DirectorAttackHomeGapN60),
        harass_min_force: v(P::DirectorHarassMinForce),
        harass_base: v(P::DirectorHarassBase),
        harass_eco_n60: v(P::DirectorHarassEcoN60),
        harass_anti_boom_n60: v(P::DirectorHarassAntiBoomN60),
        harass_home_gap_n60: v(P::DirectorHarassHomeGapN60),
        expand_gain_n60: v(P::DirectorExpandGainN60),
        expand_cost_n60: v(P::DirectorExpandCostN60),
        expand_urgency_n60: v(P::DirectorExpandUrgencyN60),
        expand_home_gap_n60: v(P::DirectorExpandHomeGapN60),
        develop_deficit_bonus: v(P::DirectorDevelopDeficitBonus),
        develop_base_bonus: v(P::DirectorDevelopBaseBonus),
        develop_gain_n60: v(P::DirectorDevelopGainN60),
        develop_cost_n60: v(P::DirectorDevelopCostN60),
        develop_rush_n60: v(P::DirectorDevelopRushN60),
        develop_home_gap_n60: v(P::DirectorDevelopHomeGapN60),
        defend_gap_base: v(P::DirectorDefendGapBase),
        defend_gap_n60: v(P::DirectorDefendGapN60),
        defend_threat_base: v(P::DirectorDefendThreatBase),
        defend_threat_n60: v(P::DirectorDefendThreatN60),
        defend_idle: v(P::DirectorDefendIdle),
        wait_growth_bonus: v(P::DirectorWaitGrowthBonus),
        wait_decline_n60: v(P::DirectorWaitDeclineN60),
        wait_cost_n60: v(P::DirectorWaitCostN60),
        wait_urgency_n60: v(P::DirectorWaitUrgencyN60),
        wait_loss_bonus: v(P::DirectorWaitLossBonus),
        trade_min_force: v(P::DirectorTradeMinForce),
        trade_min_odds_bps: v(P::DirectorTradeMinOddsBps),
        trade_base: v(P::DirectorTradeBase),
        trade_target_n60: v(P::DirectorTradeTargetN60),
        trade_target_cap: v(P::DirectorTradeTargetCap),
        trade_home_gap_n60: v(P::DirectorTradeHomeGapN60),
        trade_threat_n60: v(P::DirectorTradeThreatN60),
        trade_idle: v(P::DirectorTradeIdle),
        pivot_aa_gap: v(P::DirectorPivotAaGap),
        pivot_tech_bps: v(P::DirectorPivotTechBps),
        pivot_siege_gap: v(P::DirectorPivotSiegeGap),
        pivot_armor_aggression_bps: v(P::DirectorPivotArmorAggressionBps),
        gate_urgent_threshold_bps: v(P::DirectorGateUrgentThresholdBps),
        gate_urgent_bps: v(P::DirectorGateUrgentBps),
        gate_pressing_threshold_bps: v(P::DirectorGatePressingThresholdBps),
        gate_pressing_bps: v(P::DirectorGatePressingBps),
        gate_cautious_growth: v(P::DirectorGateCautiousGrowth),
        gate_cautious_bps: v(P::DirectorGateCautiousBps),
        share_attack_bps: v(P::DirectorShareAttackBps),
        share_harass_bps: v(P::DirectorShareHarassBps),
        share_defend_bps: v(P::DirectorShareDefendBps),
        share_idle_bps: v(P::DirectorShareIdleBps),
        cash_combat_n60: v(P::DirectorCashCombatN60),
        cash_idle_n60: v(P::DirectorCashIdleN60),
        pace_expand_bps: v(P::DirectorPaceExpandBps),
        pace_slow_bps: v(P::DirectorPaceSlowBps),
        pace_decline_growth: v(P::DirectorPaceDeclineGrowth),
        deadline_min_frames: v(P::DirectorDeadlineMinFrames),
    }
}

#[cfg(test)]
mod tests;
