//! Each static field is a prior. Only public terrain updates it. An
//! unobserved patch is never certified either exhausted or safe.
use super::*;
mod delivery;
mod finance;
use crate::{navigation::Navigation, production::Production, rules::Book};

const HORIZON: i32 = 9600;
const SAMPLE: u32 = 128;

#[derive(Default, Clone, Copy)]
struct Stock {
    left: i32,
    seen: i32,
    observed: u32,
    empty: u8,
}
impl Stock {
    fn sample(&mut self, f: Field, total: i32, known: i32, ore: i32, now: u32) {
        // A missing action or a partial fogged scan is not exhaustion. The
        // footprint is an approximate disk around the supplied medoid.
        if total == 0 {
            return;
        }
        if known * 3 < total {
            // Sparse observations still establish a lower bound on remaining ore.
            if ore > 0 {
                self.left = self.left.max(ore.min(f.cells));
                self.seen = ore;
                self.observed = now;
                self.empty = 0;
            }
            return;
        }
        let invisible = (total - known) * f.cells / total;
        self.left = (ore + invisible).min(f.cells);
        self.seen = ore;
        self.observed = now;
        self.empty = if known * 10 >= 9 * total && ore == 0 {
            self.empty.saturating_add(1)
        } else {
            0
        };
        if self.empty >= 2 {
            self.left = 0;
        } else if self.empty == 1 {
            self.left = self.left.max(3.min(f.cells));
        } else {
            self.left = self.left.max(1);
        }
    }
}

#[derive(Default)]
pub(super) struct Reserve {
    stock: BTreeMap<Cell, Stock>,
    pub(super) live: Vec<Field>,
    fund: finance::Fund,
    delivery: Option<delivery::Delivery>,
    sampled: Option<u32>,
    focus: Option<Cell>,
    near: usize,
    net: i64,
    approach: i32,
    certain: bool,
    trip: Option<i32>,
    blocker: Option<(String, i32)>,
    legs: usize,
    route_status: &'static str,
    phase: &'static str,
    // Track the opportunity, not an active order or a reserved entity.
    pub(super) planned: Option<Cell>,
    until: u32,
    redirect: u32,
    route: Option<(Cell, Cell, u32, i32)>,
    // If the best site fails a path check, consider alternatives on
    // following samples without multiplying the A* node budget.
    retry: BTreeMap<Cell, u32>,
}
impl Reserve {
    pub(super) fn update(&mut self, t: &Turn, fields: &mut Vec<Field>) {
        let now = t.w.frame;
        fields.sort_by_key(|f| t.w.home.d(f.pos));
        fields.truncate(48);
        if self.sampled.is_none_or(|s| now.saturating_sub(s) >= SAMPLE) {
            self.sampled = Some(now);
            // exploredTerrain carries *base* land types, even when the
            // whole map is visible. Only terrain rows sample live overlays.
            let sampled =
                t.w.samples()
                    .filter(|(_, c)| matches!(c.kind, Some(0..=11)))
                    .map(|(at, _)| at)
                    .collect::<std::collections::BTreeSet<_>>();
            for &f in fields.iter() {
                let radius = (f.cells.isqrt() + 2).clamp(3, 14);
                let (mut total, mut visible, mut ore) = (0, 0, 0);
                for y in -radius..=radius {
                    for x in -radius..=radius {
                        if x * x + y * y > radius * radius {
                            continue;
                        }
                        let p = Cell(f.pos.0 + x, f.pos.1 + y);
                        if !t.map.atlas.inside(p) {
                            continue;
                        }
                        total += 1;
                        if sampled.contains(&p) {
                            visible += 1;
                            ore += i32::from(t.w.ore_at(p).is_some());
                        }
                    }
                }
                self.stock
                    .entry(f.pos)
                    .or_insert(Stock {
                        left: f.cells,
                        ..Default::default()
                    })
                    .sample(f, total, visible, ore, now);
            }
        }
        for f in fields.iter_mut() {
            if let Some(s) = self.stock.get(&f.pos) {
                let n = s.left.clamp(0, f.cells);
                f.gems = ((f.gems as i64) * i64::from(n) / i64::from(f.cells)) as i32;
                f.cells = n;
            }
        }
        fields.retain(|f| f.cells >= 3);
        self.live.clone_from(fields);
    }
}

#[derive(Clone, Copy)]
struct Prospect {
    site: Field,
    remote: bool,
    value: i64,
    distance: i32,
}
fn offered(t: &Turn, code: &str) -> bool {
    t.w.offers
        .iter()
        .any(|a| a["kind"] == "produce" && a["type"] == code)
}
fn pending(w: &World, types: &[&str]) -> bool {
    list(w.view, "production")
        .iter()
        .any(|q| types.contains(&text(q, "type")))
}
fn pending_kind(w: &World, book: &Book, kind: Kind) -> bool {
    list(w.view, "production").iter().any(|q| {
        let code = text(q, "type");
        book.codes_of_kind(kind).iter().any(|c| c.as_str() == code)
    })
}
fn pending_role(w: &World, book: &Book, role: Role) -> bool {
    list(w.view, "production").iter().any(|q| {
        let code = text(q, "type");
        book.codes_of_role(role).iter().any(|c| c.as_str() == code)
    })
}

/// Both legs must finish on known ground. A partial A* result by itself
/// is never sufficient evidence for ordering the spare MCV. At most two
/// bounded searches; the second starts at the actual end of the prefix.
pub(super) fn approach(
    t: &Turn,
    nav: &mut Navigation,
    mut u: Object,
    goal: Cell,
    speed: i32,
) -> Option<i32> {
    use crate::navigation::RouteStatus;
    let before = nav.report.calls;
    let (first, done) = nav.travel(t, u, goal, speed)?;
    if done {
        return Some(first);
    }
    if nav.report.calls == before || nav.last != RouteStatus::Partial {
        return None;
    }
    let (end, length) = nav.last_leg?;
    if end.d(goal) >= u.pos.d(goal)
        || t.intel.knowledge.avoid(u.pos, end)
        || t.intel.knowledge.avoid(end, goal)
        || danger(t, end) > 0
    {
        return None;
    }
    u.pos = end;
    let (last, true) = nav.travel(t, u, goal, speed)? else {
        return None;
    };
    let frames = (length * buro_search::SCALE as u32).div_ceil(speed as u32 * 10);
    Some(last.saturating_add(frames as i32))
}

// Project a production exit on the nearest walkable perimeter square
// instead of starting the planning leg at a remote miner or a trapped
// dock occupant. The delivered vehicle will be rechecked at its true cell.
pub(super) fn exit(t: &Turn, source: Object, to: Cell) -> Option<Cell> {
    let (x, y) = t.book.profile(source).footprint;
    let (dx, dy) = (x.clamp(1, 10), y.clamp(1, 10));
    (-1..=dx)
        .flat_map(|i| (-1..=dy).map(move |j| (i, j)))
        .filter(|&(i, j)| i < 0 || j < 0 || i == dx || j == dy)
        .map(|(i, j)| Cell(source.pos.0 + i, source.pos.1 + j))
        .filter(|&p| {
            t.map.walk(p)
                && t.map.atlas.inside(p)
                && !t.w.bases.iter().any(|&b| {
                    let (x, y) = t.book.profile(b).footprint;
                    (0..x).contains(&(p.0 - b.pos.0)) && (0..y).contains(&(p.1 - b.pos.1))
                })
        })
        .min_by_key(|p| p.d(to))
}

/// Reaching the deployment cell on one side of a river says nothing
/// about the harvester's access to ore on the other side.
pub(super) fn connected(
    t: &Turn,
    nav: &mut Navigation,
    u: Object,
    goal: Cell,
    field: Cell,
) -> bool {
    let near = (-4..=4)
        .flat_map(|i| (-4..=4).map(move |j| Cell(field.0 + i, field.1 + j)))
        .filter(|&p| t.map.walk(p) && t.map.atlas.inside(p))
        .min_by_key(|&p| {
            (
                !matches!(t.map.surface(p), Some((_, _, Some(5)))),
                p.d(field),
                p.d(goal),
            )
        });
    let Some(dest) = near else {
        return false;
    };
    let worker =
        if u.code == crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance).mcv {
            crate::knowledge::yard_links_for(crate::knowledge::Faction::Alliance).worker
        } else {
            crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet).worker
        };
    let car = Object {
        pos: goal,
        code: worker,
        category: "vehicle",
        ..u
    };
    let speed = t.book.get(worker, "vehicle", 0, None).speed;
    matches!(nav.travel(t, car, dest, speed), Some((_, true)))
}
pub(super) fn cost(t: &Turn, code: &str, category: &str) -> Option<(i32, i32)> {
    let s = t.book.get(code, category, 0, None);
    let n = if category == "building" {
        t.w.count_codes(t.book.codes_of_kind(Kind::ConYard))
    } else {
        t.w.count_codes(t.book.codes_of_kind(Kind::Factory))
    };
    (s.cost_known && s.price > 0).then_some((s.price, t.book.duration(s, n.max(1))?))
}

// Existing trucks keep working until a new depot opens, then move to it
// along with the refinery's free harvester (where supported).
// Never count a mined load twice, even when two depots share the patch.
pub(super) fn marginal(
    mut local: Patch,
    mut distant: Patch,
    old: usize,
    bonus: usize,
    price: i32,
) -> i64 {
    let loads = local.loads.min(distant.loads);
    distant.loads = loads;
    let old_rate = distant.income(old, HORIZON);
    let prior = distant.income(old, local.opens.min(HORIZON));
    local.loads = loads - (prior / i64::from(distant.payout.max(1))) as i32;
    let new_rate = prior + local.income(old + bonus, HORIZON);
    new_rate - old_rate - i64::from(price)
}

impl Investment {
    /// The campaign may clear the field before the spare yard even rolls.
    pub fn escort_goal(&self, now: u32) -> Option<Cell> {
        self.convoy
            .escort
            .filter(|(_, until)| now < *until)
            .map(|x| x.0)
            .or_else(|| {
                self.reserve
                    .planned
                    .filter(|_| now < self.reserve.until || self.transfer.is_some())
            })
            .filter(|p| self.remaining(*p).is_none_or(|(n, _, _)| n >= 8))
    }
    /// A requested site whose new yard is still being financed. Once the
    /// convoy has a source, its protection is a live commitment.
    pub(crate) fn funding_only(&self, now: u32) -> Option<Cell> {
        if self.transfer.is_some() || self.destination.is_some() || self.convoy.source.is_some() {
            return None;
        }
        self.escort_goal(now).filter(|&p| {
            self.reserve.planned == Some(p) && now < self.reserve.until
                || self
                    .reserve
                    .fund
                    .status()
                    .is_some_and(|(x, y, _, _, checked)| {
                        p == Cell(x, y) && checked <= now && now - checked <= 32
                    })
        })
    }
    #[cfg(test)]
    pub(crate) fn plan_field(&mut self, p: Cell, until: u32) {
        self.reserve.planned = Some(p);
        self.reserve.until = until;
    }
    pub(super) fn release_fund(&mut self) {
        self.reserve.fund = Default::default();
    }
    pub fn capital(&self) -> i32 {
        self.convoy.capital
    }
    pub fn remaining(&self, p: Cell) -> Option<(i32, i32, u32)> {
        let stock = self.reserve.stock.get(&p)?;
        Some((stock.left, stock.seen, stock.observed))
    }
    pub fn diagnostic(&self) -> serde_json::Value {
        let r = &self.reserve;
        let local = r.focus.and_then(|p| self.remaining(p));
        serde_json::json!({"goal":r.focus.map(|p|[p.0,p.1]),"request":self.request,
            "growth":self.growth.diagnostic(),"crewMines":self.mines.diagnostic(),"fund":r.fund.status(),"fields":r.live.len(),"depleted":r.stock.values().filter(|s|s.empty>=2).count(),
            "near":r.near,"net":r.net,"haul":r.approach,"route":r.certain,"phase":r.phase,
            "travelFrames":r.trip,"interceptor":r.blocker,
            "convoy":{"action":format!("{:?}",self.convoy.assessment.action),"from":self.convoy.source.map(|c|[c.0,c.1]),"risk":self.convoy.assessment.risk,
                "expectedNet":self.convoy.assessment.margin,"required":self.convoy.assessment.safety,"local":self.convoy.support,
                "free":self.convoy.committed,"capital":self.convoy.capital},
            "routeLegs":r.legs,"routeStatus":r.route_status,
            "focusStock":local,"controlledOre":self.controlled_ore,"mobile":self.transfer.is_some(),"race":self.race.diagnostic(),
            "productionHub":self.hub.map(|p|[p.0,p.1]),"depotGoal":self.depot_goal.map(|p|[p.0,p.1]),
            "allocation":self.dispatch.iter().map(|(p,n)|(p.0,p.1,n)).collect::<Vec<_>>(),
            "unloadSlots":self.ports,
            "bridgehead":self.bridgehead().map(|p|[p.0,p.1]), "ready":self.bridgehead_ready(),"crush":self.bridgehead_crush()})
    }
    pub fn refinery_bias(&self, gate: Cell) -> i32 {
        self.reserve
            .focus
            .map_or(0, |p| (gate.d(p).min(256) - 64) * 4)
    }

    fn prospect(
        &self,
        t: &Turn,
        worker: &str,
        refine: &str,
        mcv: &str,
        depot: &str,
    ) -> Option<Prospect> {
        let w = t.w;

        let (cr, tr) = cost(t, refine, "building")?;
        let bonus = usize::from(t.book.get(refine, "building", 0, None).free_unit);
        let mut best = None;
        let assisted = convoy::enabled(t);
        let reuse = assisted
            && (w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
                    && t.policy.redeploy == Some(true));
        for &f in &self.reserve.live {
            if f.cells < 12
                || w.home.d(f.pos) > 64 * 64
                    && (!reuse
                        || !w.bases.iter().any(|b| {
                            t.book.kind(b.code) == Kind::ConYard && b.pos.d(f.pos) <= 64 * 64
                        }))
                || self
                    .reserve
                    .retry
                    .get(&f.pos)
                    .is_some_and(|until| w.frame < *until)
                || !safe_field(t, f.pos)
                    && (!assisted
                        || !t
                            .intel
                            .directive
                            .operation
                            .sector
                            .is_some_and(|q| q.d(f.pos) <= 100))
                || t.intel.knowledge.avoid(w.home, f.pos)
            {
                continue;
            }
            let gate = w
                .bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::Refinery)
                .map(|&b| dock(b))
                .min_by_key(|p| p.d(f.pos))?;
            let d = cells(gate, f.pos);
            if d < 10 {
                continue;
            }
            let Some(base) = w
                .bases
                .iter()
                .filter(|&&b| t.book.profile(b).base_normal || t.book.kind(b.code) == Kind::ConYard)
                .min_by_key(|b| b.pos.d(f.pos))
            else {
                continue;
            };
            let remote = base.pos.d(f.pos) > 14 * 14;
            let (mut delay, mut price) = (tr + t.book.builds, cr);
            if remote {
                let Some((cm, tm)) = cost(t, mcv, "vehicle") else {
                    continue;
                };
                let extra = w.count(&[mcv]) > 0
                    || pending(w, &[mcv])
                    || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
                        && t.policy.redeploy == Some(true);
                if !extra {
                    delay += tm;
                    price += cm;
                    if w.count(&[depot]) == 0 {
                        let Some((cd, td)) = cost(t, depot, "building") else {
                            continue;
                        };
                        price += cd;
                        delay += td;
                    }
                }
                delay += travel(base.pos, f.pos, t.book.get(mcv, "vehicle", 0, None).speed)
                    .min(5000)
                    * 5
                    / 4
                    + t.book.builds
                    + 96;
            }
            let old = patch(t, worker, gate, f, 0);
            let new = patch(t, worker, Cell(f.pos.0 + 5, f.pos.1), f, delay);
            let value = marginal(
                new,
                old,
                1 + usize::from(self.active > self.reserve.near + 1),
                bonus,
                price,
            );
            let distance = cells(w.home, f.pos);
            let mut score = value - i64::from(distance) * 12;
            if assisted {
                let fresh = self
                    .remaining(f.pos)
                    .is_some_and(|(_, n, at)| n >= 3 && w.frame.saturating_sub(at) < 960);
                score = convoy::score(t, f.pos, value, fresh, reuse && remote);
                if remote && danger(t, f.pos) > 0 {
                    score /= 3;
                }
            } else if remote
                && self
                    .reserve
                    .stock
                    .get(&f.pos)
                    .is_none_or(|s| s.seen < 3 || w.frame.saturating_sub(s.observed) > 960)
            {
                // An unseen static patch could already be occupied or spent.
                score /= 3;
            }
            if !assisted && remote && distance > 32 {
                // Favor the first economically viable forward base over
                // a long exposed journey to contested central resources.
                score = score * 32 * 32 / i64::from(distance * distance);
            }
            score = t.intel.directive.position.expansion(f.pos, score);
            if score > 0 && remote && assisted && t.policy.knobs.on("expansion-fund") {
                score += self.reserve.fund.bonus(f.pos, w.frame, value);
            }
            if score > 0 && self.reserve.planned == Some(f.pos) && w.frame < self.reserve.until {
                score += 900;
            }
            if score > 0 && best.is_none_or(|(v, _)| score > v) {
                best = Some((
                    score,
                    Prospect {
                        site: f,
                        remote,
                        value,
                        distance: d,
                    },
                ));
            }
        }
        best.map(|(_, p)| p)
    }

    pub(super) fn expand(
        &mut self,
        t: &Turn,
        tasks: &mut Activity,
        production: &Production,
        nav: &mut Navigation,
    ) {
        self.advance_delivery(t);
        self.select_project(t, tasks, production, nav);
        self.review_fund(t, production);
        if self.transfer.is_some() {
            self.reserve.delivery = None;
        } else if let Some(id) = self.reserve.delivery.and_then(delivery::Delivery::driver)
            && tasks.occupied.insert(id)
        {
            // The engine walks a new vehicle out of its factory. Until a
            // safe route is certified, leave this order alone.
            tasks.events.push("mcv_handoff");
        }
    }
    fn select_project(
        &mut self,
        t: &Turn,
        tasks: &mut Activity,
        production: &Production,
        nav: &mut Navigation,
    ) {
        self.request = None;
        self.convoy.reset();
        if !t.policy.knobs.on("expansion") || !t.policy.knobs.on("economy") {
            self.reserve = Reserve::default();
            return;
        }
        let w = t.w;
        self.reserve.focus = None;
        self.reserve.net = 0;
        self.reserve.near = 0;
        self.reserve.approach = 0;
        self.reserve.certain = false;
        self.reserve.trip = None;
        self.reserve.blocker = None;
        self.reserve.legs = 0;
        self.reserve.route_status = "idle";
        self.reserve.phase = "opening";
        if self.reserve.delivery.is_some_and(|d| d.leaving(t)) {
            self.reserve.phase = "factory-exit";
            self.reserve.focus = self.reserve.planned;
            return;
        }
        let assisted = convoy::enabled(t);
        let reuse = assisted
            && w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 0
            && (w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
                    && t.policy.redeploy == Some(true));
        if w.frame < (if reuse { 640 } else { 3100 })
            || self.reserve.live.is_empty()
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
            || self.selling
        {
            return;
        }
        let Some(&(yard, _, depot, mcv)) = REBUILD
            .iter()
            .find(|&&(y, f, _, _)| w.count(&[y]) > 0 && w.count(&[f]) > 0)
        else {
            return;
        };
        let Some(links) = crate::knowledge::yard_links(yard) else {
            return;
        };
        let (worker, refine) = (links.worker, links.refinery);
        self.reserve.near = self
            .reserve
            .live
            .iter()
            .filter(|f| {
                f.cells >= 10
                    && w.bases
                        .iter()
                        .any(|&b| t.book.kind(b.code) == Kind::Refinery && dock(b).d(f.pos) <= 100)
            })
            .count();
        self.reserve.phase = "hold";
        let cash = production.forecast(t, 384).free.min(w.cash.unwrap_or(0));
        if w.surplus.is_some_and(|p| p < 0)
            || w.count(TANK) == 0
            || t.intel.directive.trade.active()
        {
            self.reserve.phase = "defend";
            return;
        }
        let viable = self
            .reserve
            .live
            .iter()
            .any(|f| f.cells >= 12 && f.pos.d(w.home) < 45 * 45 && safe_field(t, f.pos));
        if viable && w.count_codes(t.book.codes_of_kind(Kind::Refinery)) >= 2 {
            let need = if self.reserve.near >= 2 { 5 } else { 4 };
            self.desired = self.desired.max(need);
            if self.active < need
                && !pending_role(w, t.book, Role::Miner)
                && offered(t, worker)
                && let Some((price, _)) = cost(t, worker, "vehicle")
                && cash >= price + 400
                && (self.active < 3 || w.frame >= 5000)
            {
                self.request = Some((233, worker));
                self.reserve.phase = "miner";
            }
        }
        if self.transfer.is_some() {
            self.reserve.focus = self.reserve.planned;
            self.reserve.phase = "transfer";
            return;
        }
        if self.active == 0 {
            return;
        }
        let Some(goal) = self.prospect(t, worker, refine, mcv, depot) else {
            return;
        };
        let p = goal.site.pos;
        self.reserve.focus = Some(p);
        self.reserve.net = goal.value;
        self.reserve.approach = goal.distance;
        self.stretch = Some(p);
        self.next_field = Some(p);
        self.extension_gain = goal.value;
        if assisted && danger(t, p) > 0 {
            self.convoy.ask(w.frame, p, 640);
            self.reserve.phase = "clear";
            return;
        }
        if !goal.remote {
            if !pending_kind(w, t.book, Kind::Refinery)
                && offered(t, refine)
                && let Some((price, _)) = cost(t, refine, "building")
                && cash >= price + 300
                && w.count_codes(t.book.codes_of_kind(Kind::Refinery)) < 6
                && (self.active >= 3 || self.reserve.near == 0)
            {
                self.request = Some((234, refine));
                self.reserve.phase = "depot";
            }
            return;
        }
        if w.frame < (if reuse { 640 } else { 3900 })
            || self.cooldown > w.frame
            || w.count(TANK) < 2
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
        {
            return;
        }
        let available = convoy::source(t, p);
        let (yard, mcv) = available.map_or((yard, mcv), |(_, y, v)| (y, v));
        let existing = available
            .map(|a| a.0)
            .filter(|b| b.code == mcv)
            .or_else(|| w.units.iter().copied().find(|u| u.code == mcv));
        if existing.is_none()
            && (w.count_codes(t.book.codes_of_role(Role::Mcv)) > 0
                || pending_role(w, t.book, Role::Mcv))
        {
            if assisted {
                self.convoy.ask(w.frame, p, 800);
            }
            self.reserve.phase = "en-route";
            return;
        }
        let spare = w.count_codes(t.book.codes_of_kind(Kind::ConYard)) >= 2
            && t.policy.redeploy == Some(true);
        let Some(source) = existing.or_else(|| available.map(|a| a.0)).or_else(|| {
            w.bases
                .iter()
                .copied()
                .filter(|b| {
                    if spare {
                        !assisted
                            && b.code == yard
                            && w.actions(*b).any(|a| a["kind"] == "undeploy")
                    } else {
                        t.book.kind(b.code) == Kind::Factory && !t.book.profile(*b).naval
                    }
                })
                .min_by_key(|b| b.pos.d(p))
        }) else {
            self.reserve.phase = "no-source";
            return;
        };
        let (goal, trip) = if let Some((_, goal, _, trip)) =
            self.reserve.route.filter(|(q, _, at, _)| {
                *q == p
                    && existing.is_none()
                    && w.frame.saturating_sub(*at) < 128
                    && self.convoy.route.as_ref().is_some_and(|(from, to, code)| {
                        *from == source.pos && *to == p && code == mcv
                    })
            }) {
            self.reserve.route_status = "cached";
            (goal, trip)
        } else {
            if existing.is_none() && w.frame % 128 >= 16 {
                return;
            }
            let shape = super::forward::landing_shape(t, yard);
            let landing = if assisted {
                t.map.expansion_site(t, p, source.pos, shape, refine)
            } else {
                t.map.landing(w, p, shape, source.pos)
            };
            let Some(goal) = landing else {
                self.reserve.phase = "no-site";
                self.reserve.retry.insert(p, w.frame.saturating_add(768));
                return;
            };
            let speed = t.book.get(mcv, "vehicle", 0, None).speed;
            let proxy = if let Some(car) = existing {
                car
            } else if let Some(pos) = exit(t, source, goal) {
                Object {
                    pos,
                    code: mcv,
                    category: "vehicle",
                    ..source
                }
            } else {
                self.reserve.phase = "no-exit";
                return;
            };
            let calls = nav.report.calls;
            let estimate = approach(t, nav, proxy, goal, speed);
            self.reserve.legs = nav.report.calls - calls;
            use crate::navigation::RouteStatus::*;
            self.reserve.route_status = match nav.last {
                Found => "found",
                Partial => "partial",
                Blocked => "blocked",
                Unknown => "unknown",
                Exhausted => "exhausted",
                Arrived => "arrived",
            };
            let Some(trip) = estimate else {
                self.reserve.phase = "route-unknown";
                let retry = if self
                    .reserve
                    .delivery
                    .and_then(delivery::Delivery::driver)
                    .is_some()
                {
                    96
                } else {
                    384
                };
                self.reserve.retry.insert(p, w.frame.saturating_add(retry));
                return;
            };
            if !connected(t, nav, proxy, goal, p) {
                self.reserve.phase = "mine-disconnected";
                self.reserve.retry.insert(p, w.frame.saturating_add(512));
                return;
            }
            if existing.is_none() {
                self.reserve.route = Some((p, goal, w.frame, trip));
                self.convoy.route = Some((source.pos, p, mcv.to_owned()));
            }
            (goal, trip)
        };
        if assisted && danger(t, goal) > 0 {
            self.convoy.ask(w.frame, p, 512);
            self.reserve.phase = "clear";
            self.reserve.retry.insert(p, w.frame.saturating_add(128));
            return;
        }
        if t.intel.knowledge.avoid(source.pos, goal) || danger(t, goal) > 0 {
            self.reserve.retry.insert(p, w.frame.saturating_add(512));
            return;
        }
        self.reserve.certain = true;
        self.reserve.trip = Some(trip);
        self.reserve.blocker =
            super::forward::interceptor(t, goal, t.book.get(mcv, "vehicle", 0, None));
        let intercept = self.reserve.blocker.as_ref().map_or(5000, |s| s.1);
        if trip + t.book.builds + 96 >= intercept {
            if assisted {
                self.convoy.ask(w.frame, p, 640);
            }
            self.reserve.phase = "intercept";
            self.reserve.retry.insert(p, w.frame.saturating_add(384));
            return;
        }
        if existing.is_none() && !spare {
            let Some((price, _)) = cost(t, mcv, "vehicle") else {
                return;
            };
            let early = assisted && self.active >= 2 && cash >= price + 2200 && w.count(TANK) >= 4;
            let installment = assisted
                && self.active >= 4
                && w.count(TANK) >= 7
                && cash >= price / 2 + 600
                && self.reserve.net > price as i64
                && production.forecast(t, 1200).free >= price + 800;
            if assisted && self.reserve.net > 1500 && self.active >= 2 && w.count(TANK) >= 4 {
                self.convoy.capital = price.min(3000);
                self.convoy.ask(w.frame, p, 640);
            }
            // An affordable prerequisite can be started before the full MCV
            // balance is available. Never relax the vehicle purchase gate.
            let unlock = !offered(t, mcv)
                && w.count(&[depot]) == 0
                && !pending(w, &[depot])
                && offered(t, depot)
                && cost(t, depot, "building").is_some_and(|(bill, _)| cash >= bill + 500)
                && self.early_fund(t, price, &production.forecast(t, 1200));
            if (!installment && !unlock && cash < price + 1000)
                || self.active < 3 && !early
                || w.frame < 4200
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) > 1
            {
                self.reserve.phase = "funding";
                return;
            }
            if offered(t, mcv) {
                self.request = Some((235, mcv));
                self.reserve.phase = "second-yard";
                self.reserve.planned = Some(p);
                self.reserve.until = w.frame.saturating_add(4000);
            } else if w.count(&[depot]) == 0 && offered(t, depot) && !pending(w, &[depot]) {
                self.request = Some((
                    if assisted && t.intel.directive.operation.required > 0 {
                        236
                    } else {
                        228
                    },
                    depot,
                ));
                self.reserve.phase = "unlock";
            }
            return;
        }
        if existing.is_none()
            && (cash < (if assisted { 1200 } else { 2200 })
                || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) < 2
                || pending_kind(w, t.book, Kind::Refinery))
        {
            return;
        }
        if existing.is_some() && !source.can("march") {
            return;
        }
        if assisted && t.intel.directive.operation.required > 0 {
            use buro_strategy::expansion::Action;
            self.convoy.ask(w.frame, p, 768);
            let decision = self
                .convoy
                .guard(t, source.pos, goal, mcv, trip, self.reserve.net);
            if decision != Action::Move {
                self.reserve.phase = match decision {
                    Action::Clear => "clear",
                    Action::Assemble => "escort",
                    _ => "cost",
                };
                if decision == Action::Wait {
                    self.reserve.retry.insert(p, w.frame.saturating_add(640));
                }
                return;
            }
        }
        let support = w
            .units
            .iter()
            .filter(|u| TANK.contains(&u.code))
            .map(|&u| travel(u.pos, goal, t.book.profile(u).speed))
            .min()
            .unwrap_or(5000);
        let case = MoveCase {
            gain: self.reserve.net,
            lost: i64::from(trip / 2),
            travel: trip,
            deploy: t.book.builds + 96,
            support,
            intercept,
            admitted: true,
            site: true,
            extension: true,
        };
        if !case.worthwhile() {
            return;
        }
        self.transfer = Some(Journey {
            actor: existing.map(|o| t.ids.id(o)),
            vehicle: mcv.into(),
            yard: source.pos,
            goal,
            until: w
                .frame
                .saturating_add((trip as u32 * 2 + 800).min(if assisted { 7800 } else { 4000 })),
            mobile: existing.is_some(),
            issued: None,
            coast: false,
            returning: false,
        });
        self.convoy.escort = None;
        tasks.events.push("mcv_transfer");
        self.reserve.phase = "transfer";
        self.reserve.planned = Some(p);
        self.reserve.until = w.frame.saturating_add(5000);
    }
}

#[cfg(test)]
mod tests;

impl Investment {
    /// Offer a short independent relocation only when the empty vehicle has
    /// no legal nearby harvest order. Never replace a loaded return trip.
    pub(super) fn redirect<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        if !t.policy.knobs.on("expansion")
            || self.imminent
            || w.frame < 3200
            || w.frame < self.reserve.redirect
            || w.frame % 64 >= 16
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
            || !w.view["exploredTerrain"].is_array()
        {
            return;
        }
        for (&id, &u) in &t.ids.units {
            if !t.book.has_role(u.code, Role::Miner)
                || t.book.mine_crew(u.code).is_some()
                || num(u.raw, "cargo") != Some(0)
                || tasks.occupied.contains(&id)
                || !u.can("march")
                || self.miners.get(&id).is_none_or(|m| {
                    w.frame.saturating_sub(m.changed) < 320
                        || m.last.is_some_and(|f| w.frame.saturating_sub(f) < 384)
                })
                || w.actions(u).any(|a| {
                    a["kind"] == "harvest"
                        && Cell::at(a).is_some_and(|p| p.d(u.pos) <= 144 && danger(t, p) == 0)
                })
            {
                continue;
            }
            let candidate = self
                .reserve
                .live
                .iter()
                .filter(|f| {
                    f.cells >= 8
                        && !self.safety.unsafe_field(f.pos)
                        && u.pos.d(f.pos) > 64
                        && u.pos.d(f.pos) <= 40 * 40
                        && self.reserve.stock.get(&f.pos).is_some_and(|stock| {
                            stock.seen >= 4 && w.frame.saturating_sub(stock.observed) < 512
                        })
                        && !t.intel.knowledge.avoid(u.pos, f.pos)
                        && safe_field(t, f.pos)
                })
                .min_by_key(|f| {
                    let return_trip = w
                        .bases
                        .iter()
                        .filter(|b| t.book.kind(b.code) == Kind::Refinery)
                        .map(|&b| cells(dock(b), f.pos))
                        .min()
                        .unwrap_or(100);
                    cells(u.pos, f.pos) + return_trip - if f.gems > 4 { 6 } else { 0 }
                });
            let Some(f) = candidate else { continue };
            let Some(p) = (-8..=8)
                .flat_map(|x| (-8..=8).map(move |y| Cell(f.pos.0 + x, f.pos.1 + y)))
                .filter(|&q| {
                    t.map.visible(q)
                        && matches!(t.map.surface(q), Some((_, _, Some(5))))
                        && danger(t, q) == 0
                })
                .min_by_key(|q| u.pos.d(*q))
            else {
                continue;
            };
            if w.actions(u)
                .any(|a| a["kind"] == "harvest" && Cell::at(a) == Some(p))
            {
                continue;
            }
            if let Some((_, true)) = nav.travel(t, u, p, t.book.profile(u).speed) {
                tasks.occupied.insert(id);
                tasks.events.push("miner_relocate");
                out.push((154, Intent::Route(u, p, false)));
                self.reserve.redirect = w.frame.saturating_add(128);
            }
            break;
        }
    }
}
