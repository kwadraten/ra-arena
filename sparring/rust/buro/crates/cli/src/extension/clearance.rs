//! Visible ore may block a paid link or a projected dock.
//! A previous order is not evidence of a hit. No persistent action IDs.
use super::*;
use crate::{
    combat::Activity,
    execute::{Intent, Plan},
};
use buro_tasks::Actor;
const BUDGET: usize = 1536;
mod harvest;
mod space;
pub(super) use harvest::targets;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct Site {
    goal: Cell,
    footprint: Rect,
    code: &'static str,
    cell: Cell,
    score: i32,
    queued: bool,
    delivery: Option<harvest::Delivery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Harvest,
    Fire { radius: i32 },
}
#[derive(Clone, Copy)]
struct Work {
    site: Site,
    task: Job,
    actor: Actor,
    sent: u32,
    stopping: bool,
    // Dispatch time remains diagnostic even if a later observation contradicts it.
    stopped: Option<u32>,
    orphaned: Option<u32>,
    // Earliest frame from which the in-flight projectile wait can count.
    clear_since: Option<u32>,
    seen: Option<u32>,
    ready: Option<u32>,
    placed: Option<u32>,
}

impl Work {
    fn needs_stop(&mut self, u: Object, now: u32, a: &mut Activity) -> bool {
        if self.stopped.is_some_and(|sent| now <= sent) {
            return false;
        }
        let mission = text(u.raw, "mission");
        let attacking = mission == "Attack";
        // A visible object or a different, fully specified cell is a new
        // task. Missing target coordinates cannot rule out the old shot.
        let other_cell = matches!(
            (num(u.raw, "targetX"), num(u.raw, "targetY")),
            (Some(x @ 0..=511), Some(y @ 0..=511)) if Cell(x, y) != self.site.cell
        );
        let changed = attacking && (!text(u.raw, "target").is_empty() || other_cell);
        if attacking && !changed {
            if self.clear_since.take().is_some() {
                a.events.push("clearance_still_firing");
            }
        } else if changed || self.stopped.is_some() && !matches!(mission, "" | "Unknown") {
            self.clear_since.get_or_insert(now);
        }
        self.clear_since.is_none() && (self.stopped.is_none() || attacking)
    }
}

#[derive(Default)]
pub struct Manager {
    job: Option<Work>,
    pending: Option<Work>,
    retry: u32,
    waiting: Option<(Cell, u32)>,
    pub report: Option<Value>,
}

// The explored map may still show buildable base land with no live overlay
// sample. Only the current placement menu can fill in missing observations.
fn live_ground(t: &Turn, footprint: Rect, offered: bool) -> impl Fn(Cell) -> bool {
    let mut seen = BTreeMap::new();
    for (p, sample) in t.w.samples().filter(|(p, _)| footprint.dist(*p) == 0) {
        let clear = (offered || !t.map.blocks_foundation(p, false))
            && sample.ore.is_none_or(|n| n == 0)
            && !sample.gems
            && sample.object.is_empty()
            && sample.kind.map_or(offered, |kind| {
                kind != 5 && u8::try_from(kind).is_ok_and(|k| t.book.buildable_land(k))
            });
        // Never let another row overwrite contradictory evidence.
        *seen.entry(p).or_insert(true) &= clear;
    }
    move |p| seen.get(&p).copied().unwrap_or(offered)
}

fn safe(t: &Turn, at: Cell) -> bool {
    t.map.visible(at)
        && !t.intel.knowledge.hazards.iter().any(|h| h.contains(at))
        && !t.intel.targets.iter().any(|e| {
            e.enemy
                && e.center().d(at)
                    <= (e.stats.primary.range.max(e.stats.secondary.range) / 256 + 6)
                        .clamp(14, 32)
                        .pow(2)
        })
}

fn target(t: &Turn, m: &Investment, a: &Activity) -> Option<Cell> {
    if m.imminent
        || m.selling
        || m.recovering().is_some()
        || m.destination.is_some()
        || t.intel.directive.trade.active()
        || t.w.count(YARD) == 0
        || t.w.ores.is_empty()
        || a.rear_alarm.is_some()
    {
        return None;
    }
    let suitable = |q: Cell| {
        !t.w.bases
            .iter()
            .any(|b| REFINERY.contains(&b.code) && b.pos.d(q) < 81)
            && !t.intel.knowledge.avoid(t.w.home, q)
            && m.remaining(q).is_none_or(|(n, _, _)| n >= 8)
    };
    a.extension
        .goal
        .into_iter()
        .chain(m.stretch)
        .chain(m.next_field)
        .chain(a.outlook.support)
        .find(|q| suitable(*q))
        .or_else(|| {
            t.map
                .atlas
                .fields
                .iter()
                .filter(|f| f.cells >= 12 && suitable(f.pos))
                .min_by_key(|f| f.pos.d(t.w.home))
                .map(|f| f.pos)
        })
}

// Only value buildings already in the real queue or specifically requested by
// the expansion planner. A blocked placement cannot authorize extra production.
fn project(t: &Turn, m: &Investment, prod: &Production, a: &Activity, goal: Cell) -> Option<Site> {
    if !a.extension.path.is_empty() {
        // One active route owns this target. A clear solution does not
        // authorize a second, unrelated obstacle-removal project.
        return harvest::scheduled(t, a, goal);
    }
    let mut builds = Vec::new();
    for &code in POWER
        .iter()
        .chain(REFINERY)
        .chain(BARRACKS)
        .chain(FACTORY)
        .chain(DEFENSE)
    {
        let queued = list(t.w.view, "production")
            .iter()
            .any(|q| q["type"] == code && matches!(text(q, "state"), "building" | "ready"));
        if !queued
            && a.extension
                .request
                .or(m.request)
                .is_none_or(|(_, k)| k != code)
        {
            continue;
        }
        let Some(b) = value::build(t, prod, code) else {
            continue;
        };
        if b.link || REFINERY.contains(&code) || DEFENSE.contains(&code) && goal.d(t.w.home) < 324 {
            builds.push((!queued, b));
        }
    }
    if builds.is_empty() {
        return None;
    }
    builds.sort_by_key(|(future, b)| (*future, b.price));
    let l = Layout::read(t, goal);
    let mut trials = 0;
    let mut best = None;
    for (future, b) in builds.into_iter().take(3) {
        let mut clean = i32::MAX;
        let mut candidate = None;
        let refinery = REFINERY.contains(&b.code);
        for &provider in l.anchors.iter().take(3) {
            let start = provider.dist(goal);
            if !(16..=48 * 48).contains(&start) || b.adj > 6 || b.adj < 0 {
                continue;
            }
            let end = provider.end();
            for y in provider.at.1 - b.size.1 - b.adj..=end.1 + b.adj + 1 {
                for x in provider.at.0 - b.size.0 - b.adj..=end.0 + b.adj + 1 {
                    let r = Rect {
                        at: Cell(x, y),
                        size: b.size,
                    };
                    let d = r.location(b.code, goal);
                    if d + 4 >= start || !provider.ring(r, b.adj) || refinery && d > 81 {
                        continue;
                    }
                    trials += 1;
                    if trials > BUDGET {
                        return best;
                    }
                    let mut ore = r.cells().filter(|p| l.ore.contains(p));
                    let cell = ore.next();
                    if ore.next().is_some()
                        || !l.available(t, r, b.code, &[], false, cell.as_slice())
                    {
                        continue;
                    }
                    let Some(cell) = cell else {
                        clean = clean.min(d);
                        continue;
                    };
                    if !safe(t, cell)
                        || !r.cells().all(|q| t.map.visible(q))
                        || t.w.units.iter().any(|o| r.dist(o.pos) == 0)
                    {
                        continue;
                    }
                    if candidate.is_none_or(|(old, _, _)| d < old) {
                        candidate = Some((d, r, cell));
                    }
                }
            }
        }
        let Some((d, footprint, cell)) = candidate else {
            continue;
        };
        // Walking around a single obstacle is preferred when an equivalent
        // clean placement exists. Use actual squared distances to break ties.
        if clean <= d + 3 {
            continue;
        }
        let improvement = if clean == i32::MAX {
            8
        } else {
            ((clean.isqrt() - d.isqrt()) * 2 + i32::from(clean > d + 8)).min(8)
        };
        if improvement < 2 {
            continue;
        }
        let score = improvement * 210 + i32::from(refinery) * 240 - i32::from(future) * 150;
        if best.is_none_or(|s: Site| s.score < score) {
            best = Some(Site {
                goal,
                footprint,
                code: b.code,
                cell,
                score,
                queued: !future,
                delivery: None,
            });
        }
    }
    best
}

fn actor<'a>(t: &Turn<'_, 'a>, a: &Activity, site: Site) -> Option<(Work, &'a Value)> {
    let cell = site.cell;
    if !safe(t, cell) {
        return None;
    }
    let gem = t.w.ore_at(cell)?;
    let mut best = None;
    for (&id, &u) in &t.ids.units {
        if !a.free_for_front(id)
            || a.riders.contains_key(&id)
            || t.intel.directive.trade.force.contains(&id)
            || a.retiring.contains(&u.pos)
            || u.pos.d(cell) > 196
            || u.hp.is_some_and(|h| h < 65)
            || !safe(t, u.pos)
            || t.intel.knowledge.avoid(u.pos, cell)
        {
            continue;
        }
        let miner = harvest::worker(t, u, site.continues(id));
        if !miner && site.delivery.is_some() {
            continue;
        }
        let kind = if miner { "harvest" } else { "force_attack" };
        let Some(order) = t.w.actions(u).find(|q| {
            q["kind"] == kind && text(q, "target").is_empty() && Cell::at(q) == Some(cell)
        }) else {
            continue;
        };
        let (task, price) = if miner {
            (Job::Harvest, u.pos.d(cell).isqrt() * 28 + 30)
        } else {
            let gun = t.book.profile(u).primary;
            let steps = t.book.ore_removal(u);
            if steps == 0
                || !u.can("stop") && !u.can("guard")
                || u.pos == cell
                || u.pos.d(cell) > 50
                || crate::strategic::point(u.pos).distance(crate::strategic::point(cell))
                    > gun.range
                || t.intel
                    .directive
                    .operation
                    .escort
                    .is_some_and(|p| p.d(u.pos) <= 100)
                || t.intel.directive.operation.allocation.now.assault
                || t.intel.directive.operation.recall
                || t.intel.directive.operation.advancing
            {
                continue;
            }
            let radius = (gun.radius + 255) / 256;
            let clear = |p: Cell| p.d(cell) > radius * radius;
            if !t.w.units.iter().all(|o| clear(o.pos))
                || !t.w.bases.iter().all(|&b| {
                    let size = t.book.profile(b).footprint;
                    geometry::shape(size) && Rect { at: b.pos, size }.dist(cell) > radius * radius
                })
                || !t.w.targets.values().all(|o| clear(o.pos))
                || !list(t.w.view, "allies")
                    .iter()
                    .all(|o| Cell::at(o).is_none_or(clear))
            {
                continue;
            }
            let loss = if gem { t.book.gems } else { t.book.ore };
            if loss <= 0 {
                continue;
            }
            let opportunity = loss
                .saturating_mul(12)
                .saturating_add((12 / i32::from(steps)) * gun.reload);
            (Job::Fire { radius }, opportunity)
        };
        if price >= site.score || best.is_some_and(|(old, _, _)| old <= price) {
            continue;
        }
        best = Some((
            price,
            Work {
                site,
                task,
                actor: id,
                sent: t.w.frame,
                stopping: false,
                stopped: None,
                orphaned: None,
                clear_since: None,
                seen: None,
                ready: None,
                placed: None,
            },
            order,
        ));
    }
    best.map(|(_, job, order)| (job, order))
}

fn combat_event(t: &Turn, job: Work) -> bool {
    let victim = job.site.cell;
    if !safe(t, victim) || t.intel.directive.trade.active() {
        return true;
    }
    let Job::Fire { radius } = job.task else {
        return false;
    };
    t.w.units.iter().any(|u| u.pos.d(victim) <= radius * radius)
        || !list(t.w.view, "allies")
            .iter()
            .all(|o| Cell::at(o).is_none_or(|at| at.d(victim) > radius * radius))
        || t.w.bases.iter().any(|&b| {
            Rect {
                at: b.pos,
                size: t.book.profile(b).footprint,
            }
            .dist(victim)
                <= radius * radius
        })
        || t.w
            .targets
            .values()
            .any(|b| b.pos.d(victim) <= radius * radius)
}
impl Manager {
    fn assign<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        site: Site,
        ready: Option<u32>,
    ) {
        let Some((mut job, order)) = actor(t, a, site) else {
            return;
        };
        if t.ids
            .get(job.actor)
            .is_none_or(|u| crate::posture::reserved(job.actor, u, a, out))
        {
            return;
        }
        // Changing to the next ore tile cannot renew a placement wait.
        job.ready = ready;
        a.extension.reserved_site = Some((site.code, site.footprint.at));
        a.occupied.insert(job.actor);
        out.push((197, Intent::Offered(order)));
        if let Job::Fire { radius } = job.task {
            a.extension.exclusion = Some((site.cell, radius));
            if !DEFENSE.contains(&site.code) {
                a.extension.defer = Some(site.code);
            }
        }
        self.pending = Some(job);
        let Cell(x, y) = site.cell;
        self.report = Some(
            json!({"goal":[site.goal.0,site.goal.1],"cell":[x,y],"code":site.code,"at":[site.footprint.at.0,site.footprint.at.1],"score":site.score,"proposal":text(order,"kind")}),
        );
    }

    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        p: &Production,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        self.prepare(t, m, p, a, out);
        recheck(t, a, out);
    }

    fn prepare<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        m: &Investment,
        p: &Production,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        self.pending = None;
        self.report = None;
        let now = t.w.frame;
        let enabled = ["extension", "economy", "clearance"]
            .iter()
            .all(|k| t.policy.knobs.on(k));
        if enabled && self.job.is_none() {
            self.make_room(t, m, a, out, None);
        } else if !enabled {
            self.waiting = None;
        }
        if let Some(mut job) = self.job.take() {
            let s = job.site;
            let dt = now.saturating_sub(job.sent);
            let open = t.w.offers.iter().any(|x| {
                x["kind"] == "place" && x["type"] == s.code && Cell::at(x) == Some(s.footprint.at)
            });
            let ground = live_ground(t, s.footprint, open);
            let ore = t.w.ore_at(s.cell).is_some();
            let observed = ground(s.cell);
            if job.seen.is_none() && observed {
                job.seen = Some(now);
                a.events.push("clearance_observed");
            }
            let finished = job.placed.is_some()
                && t.w
                    .bases
                    .iter()
                    .any(|b| b.code == s.code && b.pos == s.footprint.at);
            if list(t.w.view, "production")
                .iter()
                .any(|q| q["type"] == s.code && q["state"] == "ready")
                || t.w
                    .offers
                    .iter()
                    .any(|q| q["kind"] == "place" && q["type"] == s.code)
            {
                job.ready.get_or_insert(now);
            }
            let clear = observed && s.footprint.cells().all(ground);
            // A worker's lease can end long before the factory delivers
            // the new building. Retain the observed site, never its worker.
            let needs_actor = !clear || job.task != Job::Harvest;
            let expired = dt
                > if !needs_actor {
                    2400
                } else if job.task == Job::Harvest {
                    640
                } else {
                    320
                };
            let active = s.active(t, a, open);
            let cancelled = s.delivery.is_some()
                && (m.next_field.or(m.stretch) != Some(s.goal)
                    || s.queued && !active
                    || m.destination.is_some()
                    || m.bridgehead().is_some()
                    || needs_actor
                        && (!a.free_for_front(job.actor)
                            || t.ids
                                .get(job.actor)
                                .is_none_or(|u| !harvest::operational(t, u))));
            let conflict = !enabled
                || now < job.sent
                || cancelled
                || m.imminent
                || m.selling
                || m.recovering().is_some()
                || a.rear_alarm.is_some()
                || combat_event(t, job)
                || needs_actor
                    && (a.breaking.contains(&job.actor)
                        || t.ids.get(job.actor).is_none_or(|u| !safe(t, u.pos)));
            if active && !conflict && !expired && !finished {
                a.extension.reserved_site = Some((s.code, s.footprint.at));
            }
            if observed
                && !conflict
                && !expired
                && active
                && !open
                && !finished
                && let Some(next) = s.next(t, job.actor)
            {
                self.assign(t, a, out, next, job.ready);
            }
            job.stopping |= expired || !ore || conflict || !active && (s.queued || dt > 96);
            // A gap on a still-visible tile can recover within the original
            // lease. Do not keep the worker or defer a queue while waiting.
            let gap =
                job.task == Job::Harvest && !ore && !observed && !conflict && !expired && active;
            let mut protected = false;
            if let Job::Fire { radius } = job.task {
                if job.stopping {
                    if let Some(u) = t.ids.get(job.actor) {
                        // Stop is sent through the current alias, even on a fog or
                        // combat interruption. Never use an old ground action ID.
                        let stop = if !job.needs_stop(u, now, a)
                            || crate::posture::reserved(job.actor, u, a, out)
                        {
                            None
                        } else if u.can("stop") {
                            Some(Intent::Stance(u, "stop"))
                        } else if u.can("guard") {
                            Some(Intent::Stance(u, "guard"))
                        } else {
                            t.w.actions(u)
                                .find(|q| q["kind"] == "move")
                                .map(Intent::Offered)
                        };
                        if let Some(cancel) = stop {
                            out.push((255, cancel));
                            a.occupied.insert(job.actor);
                        }
                    } else {
                        // No alias survives. Do not stop an unrelated unit.
                        if job.orphaned.is_none() {
                            a.events.push("clearance_actor_lost");
                            job.orphaned = Some(now);
                        }
                        // Even after alias loss an old standing order could
                        // keep firing. No new actor inherits its stop command.
                        let possible = t.w.units.iter().any(|&u| {
                            let gun = t.book.profile(u).primary;
                            t.book.ore_removal(u) > 0
                                && crate::strategic::point(u.pos)
                                    .distance(crate::strategic::point(s.cell))
                                    <= gun.range + 256
                        });
                        if possible {
                            job.clear_since = None;
                        } else {
                            job.clear_since.get_or_insert(now);
                        }
                    }
                } else {
                    a.occupied.insert(job.actor);
                }
                protected = job.clear_since.is_none_or(|at| now.saturating_sub(at) < 48);
                if protected {
                    a.extension.exclusion = Some((s.cell, radius));
                }
            }
            if job.task == Job::Harvest
                && active
                && clear
                && !open
                && !finished
                && !conflict
                && !expired
                && job.ready.is_some_and(|at| now.saturating_sub(at) < 128)
            {
                self.make_room(t, m, a, out, Some(job));
            }
            if open && !protected && clear && !conflict && !expired {
                a.extension
                    .picks
                    .insert(s.code.to_owned(), (s.footprint.at, 4800));
                a.events.push("clearance_place_available");
            } else if job.ready.is_some_and(|at| now.saturating_sub(at) < 128)
                && !m.imminent
                && !m.selling
                && !DEFENSE.contains(&s.code)
                && !expired
                && job.orphaned.is_none()
                && (!job.stopping || protected || self.pending.is_some())
            {
                // A bounded wait only. Never delay a defense queue or an emergency.
                a.extension.defer = Some(s.code);
            }
            if job.task == Job::Harvest && !job.stopping {
                a.occupied.insert(job.actor);
            }
            self.report.get_or_insert_with(||
                json!({"code":s.code,"at":[s.footprint.at.0,s.footprint.at.1],"cell":[s.cell.0,s.cell.1],
                "sent":job.sent,"observed":job.seen,"stopped":job.stopped,"orphaned":job.orphaned,"clearSince":job.clear_since,"open":open,"completed":finished}),
            );
            if finished {
                a.verified += 1;
                a.events.push("clearance_placed");
                self.retry = now.saturating_add(160);
            } else if !protected
                && (job.orphaned.is_some()
                    || cancelled
                    || (job.seen.is_none() && job.stopping && !gap)
                    || expired
                    || job.ready.is_some_and(|at| now.saturating_sub(at) > 256)
                    || job.seen.is_some() && ore
                    || !active && dt > 128 && job.placed.is_none())
            {
                a.interrupted += 1;
                a.events.push("clearance_released");
                self.retry = now.saturating_add(384);
            } else {
                self.job = Some(job);
            }
            return;
        }
        if !enabled || now < self.retry || now % 64 >= 16 {
            return;
        }
        let Some(goal) = target(t, m, a) else {
            return;
        };
        let Some(site) = project(t, m, p, a, goal) else {
            return;
        };
        a.opportunities += 1;
        self.assign(t, a, out, site, None);
    }
    pub fn submitted(&mut self, t: &Turn, orders: &[String], a: &mut Activity) {
        if let Some(work) = self.pending.take()
            && let Some(u) = t.ids.get(work.actor)
            && t.w.actions(u).any(|q| {
                Cell::at(q) == Some(work.site.cell)
                    && text(q, "target").is_empty()
                    && orders.iter().any(|k| k == text(q, "id"))
                    && text(q, "kind")
                        == if work.task == Job::Harvest {
                            "harvest"
                        } else {
                            "force_attack"
                        }
            })
        {
            a.events.push(if work.task == Job::Harvest {
                "clearance_harvest"
            } else {
                "clearance_fire"
            });
            self.job = Some(work);
        }
        let Some(job) = self.job.as_mut() else {
            return;
        };
        if job.stopping
            && matches!(job.task, Job::Fire { .. })
            && job.clear_since.is_none()
            && let Some(u) = t.ids.get(job.actor)
            && orders.iter().any(|id| {
                id == &format!("r:{}:stop:{}", t.w.tick, u.id)
                    || id == &format!("r:{}:guard:{}", t.w.tick, u.id)
                    || t.w
                        .actions(u)
                        .any(|q| q["kind"] == "move" && q["id"] == *id)
            })
        {
            job.stopped = Some(t.w.frame);
            job.clear_since = Some(t.w.frame);
            a.events.push("clearance_stop");
        }
        if t.w.offers.iter().any(|o| {
            o["kind"] == "place"
                && o["type"] == job.site.code
                && Cell::at(o) == Some(job.site.footprint.at)
                && orders.iter().any(|id| o["id"] == *id)
        }) {
            job.placed = Some(t.w.frame);
            a.events.push("clearance_placement");
        }
    }
}

/// The takeover planner can offer a defense site before clearance knows
/// which tile will be shelled. Release its lane for this turn's normal
/// placement if the original offer now overlaps a pending shot.
fn recheck(t: &Turn, a: &mut Activity, out: &mut Plan) {
    use crate::takeover::Reserve;
    if a.extension.exclusion.is_none() && a.extension.defer.is_none() {
        return;
    }
    out.retain(|(_, intent)| {
        let Intent::Offered(action) = intent else {
            return true;
        };
        if action["kind"] != "place" || a.extension.accepts(t, action) {
            return true;
        }
        if action["category"] == "defense"
            && let Reserve::Intercept(at) = a.reserve
            && Cell::at(action) == Some(at)
        {
            a.reserve = Reserve::Open;
            a.events.push("reserve_withdrawn");
        }
        false
    });
}
