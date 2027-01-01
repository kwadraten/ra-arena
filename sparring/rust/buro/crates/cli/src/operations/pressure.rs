//! Occupy successive safe posts along a supply route or at a tech site. This order
//! can neither authorize an assault nor consume a defender or an escort.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Post {
    pub step: Cell,
    pub goal: Cell,
    /// Visible economic contact. A mineral patch is a navigation anchor,
    /// never proof that a worker is still standing on that cell.
    aim: Option<Cell>,
    pub minimum: i32,
    pub risk: i32,
    pub value: i32,
    pub focus: &'static str,
    pub on_site: i32,
    pub peak: i32,
    pub regroup: Option<Cell>,
    pub held: u32,
    // Only tight shots at the edge of a reserve need explicit stations.
    // A generic formation centered on one legal cell could cross the line.
    stations: Option<Line>,
}

#[derive(Clone, Copy, Debug)]
struct Line {
    slots: [Cell; 12],
    count: usize,
}

impl Post {
    pub fn stations(&self) -> Option<&[Cell]> {
        self.stations.as_ref().map(|line| &line.slots[..line.count])
    }

    /// Pass a focus hint only on the final approach. It cannot authorize
    /// a chase or remove the tactical target check.
    pub fn fire_target(self) -> Option<Cell> {
        self.aim
            .filter(|&p| self.step.d(self.goal) <= 64 && self.step.d(p) <= 64)
    }
    pub fn diagnostic(self) -> Value {
        json!({"step":[self.step.0,self.step.1],"goal":[self.goal.0,self.goal.1],
               "minimum":self.minimum,"risk":self.risk,"value":self.value,
               "focus":self.focus,"aim":self.aim.map(|p|[p.0,p.1]),
               "present":self.on_site,"sent_power":self.peak,"held":self.held})
    }
}

// Count remembered crews for this owner, including those momentarily
// outside vision. An empty estimate is not evidence of a lone worker.
fn thin_supply(t: &Turn, owner: &str) -> bool {
    t.intel.directive.local_pressure == 0
        && t.intel
            .knowledge
            .enemies
            .get(owner)
            .is_some_and(|q| matches!(q.workers, 1 | 2))
}

fn direct(focus: &str) -> bool {
    matches!(focus, "producer" | "miner" | "technology")
}

#[derive(Default)]
pub(super) struct Memory {
    duty: Option<Duty>,
    defer: Option<(Cell, u32)>,
}

#[derive(Clone, Copy)]
struct Duty {
    post: Post,
    started: u32,
    seen: u32,
    reached: Option<u32>,
    present: i32,
    peak: i32,
}

impl Duty {
    fn covers(&self, p: Cell, focus: &str) -> bool {
        self.post.goal == p || direct(focus) && self.present > 0 && self.post.step.d(p) <= 64
    }
}

impl Memory {
    pub fn submitted(&mut self, t: &Turn, a: &Activity, orders: &crate::execute::Dispatch) {
        let d = &t.intel.directive.operation;
        let (Some(post), Some(tank)) = (d.pressure, d.tank) else {
            self.duty = None;
            return;
        };
        let now = t.w.frame;
        // Re-form at the last secure waypoint if the next leg would split
        // the column. Retain the actual previous post, not the proposed one.
        if a.events.contains(&"campaign_pressure_reform")
            && let Some(v) = &mut self.duty
            && Some(v.post.step) == post.regroup
            && now.saturating_sub(v.started) <= 720
        {
            v.seen = now;
            return;
        }
        let prior = self.duty.filter(|v| {
            v.post.step == post.step
                && now.saturating_sub(v.seen) <= 48
                && v.covers(post.goal, post.focus)
        });
        let mut sent = false;
        let mut around = 0;
        let mut body = 0;
        let mut present = 0;
        for (&id, o) in &a.assignments {
            if o.role != Role::Blockade || o.goal != post.step || a.breaking.contains(&id) {
                continue;
            }
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            if !is_ours(t, u) {
                continue;
            }
            let k = power(u, t.book.profile(u), tank);
            if k == 0 {
                continue;
            }
            body += k;
            sent |= orders
                .get(&id)
                .is_some_and(|cmd| cmd.advances(u.pos, post.step, foreign(t, a, id)));
            if u.pos.d(post.step) <= 64 {
                around += 1;
                present += k;
            }
        }
        // Three scouts reaching a cheap post must not release the rest
        // of a large formation. Test attendance against the real peak.
        let peak = body.max(prior.map_or(0, |v| v.peak));
        let arrived = around >= 3 && present * 3 >= peak * 2;
        // An accepted march establishes an attempt, never control. Carry
        // over a live leg through command suppression, but release it when
        // the assigned group is actually withdrawn or redirected.
        self.duty = if body >= post.minimum && (sent || arrived || prior.is_some()) {
            // A new target cannot inherit control. Nor can switching back
            // and forth extend the deadline for the same uncompleted leg.
            let reached = arrived.then(|| {
                prior
                    .filter(|p| p.post.goal == post.goal)
                    .and_then(|p| p.reached)
                    .unwrap_or(now)
            });
            Some(Duty {
                post,
                started: prior.map_or(now, |v| v.started),
                seen: now,
                reached,
                present,
                peak,
            })
        } else {
            None
        };
    }

    pub fn choose(&mut self, t: &Turn, f: &Front<'_>) -> Option<Post> {
        let now = t.w.frame;
        let old = self.duty.filter(|v| now.saturating_sub(v.seen) <= 48);
        if let Some(v) = old
            && v.reached.is_none()
            && now.saturating_sub(v.started) > 720
        {
            self.defer = Some((v.post.goal, now.saturating_add(480)));
            self.duty = None;
            return None;
        }
        let mut tasks = f.options(t);
        // Follow the mineral patch from afar; a moving miner one tile
        // away is not a reason to turn the entire column around.
        for (p, _, kind) in &mut tasks {
            if *kind != "miner" || f.origin.d(*p) <= 18 * 18 {
                continue;
            }
            if let Some(old) = old.filter(|v| v.post.focus == "miner" && v.post.goal.d(*p) <= 81) {
                *p = old.post.goal;
            } else if let Some(&patch) = f
                .fields
                .points
                .iter()
                .zip(&f.fields.data)
                .filter(|(q, d)| d.resource > 0 && p.d(**q) <= 64)
                .map(|(q, _)| q)
                .min_by_key(|q| p.d(**q))
            {
                *p = patch;
            }
        }
        // Carry a target through small changes in the resource rankings.
        // An exposed producer can preempt a traffic post.
        for q in &mut tasks {
            if old.is_some_and(|v| v.post.goal == q.0) {
                q.1 += 2200;
            }
        }
        tasks.sort_unstable_by_key(|&(p, v, k)| (p, Reverse(v), k));
        tasks.dedup_by_key(|q| q.0);
        tasks.sort_unstable_by_key(|&(p, v, k)| (Reverse(v), p, k));
        let mut best = None;
        for (target, value, kind) in tasks.into_iter().take(24) {
            if self
                .defer
                .is_some_and(|(p, end)| now < end && p.d(target) <= 25)
            {
                continue;
            }
            let previous = old.filter(|v| v.post.goal == target);
            let valid = f.evaluate(t, target, value, kind, old);
            let retained =
                previous.filter(|v| v.reached.is_some_and(|at| now.saturating_sub(at) <= 320));
            let still_here = || {
                let mut current = retained?;
                // If the next leg enters hostile fire or crosses a lake,
                // retain the current safe post instead of returning to base.
                // Re-estimate this post on today's legal contacts.
                current.reached = None;
                f.evaluate(t, target, value, kind, Some(current))
            };
            let Some(mut proposal) = valid.or_else(still_here) else {
                if previous.is_some() {
                    self.defer = Some((target, now.saturating_add(192)));
                }
                continue;
            };
            if let Some(prev) = previous.filter(|v| v.post.step == proposal.step) {
                proposal.on_site = prev.present;
                proposal.peak = prev.peak;
                proposal.held = prev.reached.map_or(0, |at| now.saturating_sub(at));
            }
            let score = proposal.value;
            if score > 0 && best.is_none_or(|v: Post| score > v.value) {
                best = Some(proposal);
            }
        }
        best
    }
}

pub(super) struct Front<'a> {
    pub goal: Cell,
    pub origin: Cell,
    pub budget: i32,
    pub tank: Stats,
    pub foes: &'a [Sighting<'a>],
    pub fields: &'a targets::Districts,
    pub survey: &'a Survey,
}

impl Front<'_> {
    fn options(&self, t: &Turn) -> Vec<(Cell, i32, &'static str)> {
        let mut out = Vec::new();
        let span = t.w.home.d(self.goal).isqrt();
        for e in self
            .foes
            .iter()
            .filter(|e| e.seen && !e.stats.naval && e.pos.d(t.w.home) > 144)
        {
            let (base, kind) =
                if e.fixed && (t.book.kind(e.name) == Kind::Refinery || e.stats.income > 0) {
                    (7800, "producer")
                } else if !e.fixed && t.book.has_role(e.name, UnitRole::Miner) {
                    (6800, "miner")
                } else if e.fixed
                    && e.denial > 0
                    && e.hp > 0
                    && t.book.kind(e.name) != Kind::Factory
                    && self.tank.hit(&e.stats).damage > 0
                {
                    // A sustained post must stay outside the factory reserve
                    // radius in safe(). A quick local shot has its own task.
                    (5000 + e.denial.min(4000), "technology")
                } else {
                    continue;
                };
            // The worker may cross the reserve. The entire firing line
            // still stays outside it, with a current track checked below.
            if e.pos.d(self.goal) >= 14 * 14 || kind == "miner" && thin_supply(t, e.owner) {
                out.push((e.pos, base - self.origin.d(e.pos).isqrt() * 16, kind));
            }
        }
        for (&p, d) in self.fields.points.iter().zip(&self.fields.data) {
            if !d.accessible || d.escort || d.guarded || d.distance < 14 {
                continue;
            }
            let to = p.d(self.goal).isqrt();
            if to < 17
                || to + 10 > span
                || p.d(t.w.home).isqrt() * 3 < span
                || d.distance + to > span * 3 / 2 + 14
            {
                continue;
            }
            let (prize, kind) = if d.resource > 0 {
                (d.resource.min(32000) / 16 + 1300, "field")
            } else if d.gate {
                (900, "gate")
            } else if d.asset > 0 {
                (d.asset.min(3000) + 700, "site")
            } else {
                continue;
            };
            let value = prize + (span - to).min(96) * 22 - self.origin.d(p).isqrt() * 8;
            out.push((p, value, kind));
        }
        // A barren map still has approach roads. Never walk the last
        // section into the base because its objective happened to be cheap.
        for p in self.survey.route(self.goal).take(64) {
            let to = p.d(self.goal).isqrt();
            if to >= 24 && to + 15 < span && p.d(t.w.home) >= 16 * 16 {
                out.push((p, 900 + (span - to).min(96) * 12, "route"));
            }
        }
        out
    }
    fn safe(&self, t: &Turn, p: Cell) -> bool {
        t.map.atlas.inside(p)
            && t.map.walk(p)
            && !t.map.obstruction(p)
            && self.survey.reachable(p)
            && !t.map.surface(p).is_some_and(|(f, _, _)| f & 8 != 0)
            && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            && t.w.bases.iter().all(|b| b.pos.d(p) > 9)
            && !self.foes.iter().any(|e| {
                e.fixed
                    && e.quality >= 25
                    && (e.force() > 0 && e.pos.d(p) <= (e.radius + 4).pow(2)
                        || matches!(t.book.kind(e.name), Kind::ConYard | Kind::Factory)
                            && e.pos.d(p) < 14 * 14)
            })
    }
    fn risk(&self, t: &Turn, p: Cell) -> i32 {
        let mut force = 0;
        for e in self.foes.iter().filter(|e| e.force() > 0 && !e.fixed) {
            let gap = point(p).distance(point(e.pos)) - (e.radius + 3) * SCALE;
            if gap > 0
                && (e.stats.speed <= 0
                    || t.map.has_terrain()
                        && !e.stats.air
                        && !e.stats.aircraft
                        && !e.stats.amphibious
                        && self.survey.separated(p, e.pos))
            {
                continue;
            }
            let eta = gap.max(0) / e.stats.speed.max(1);
            let share = if eta <= 96 {
                100
            } else if eta <= 240 {
                60
            } else if eta <= 352 {
                25
            } else {
                0
            };
            force += e.force() * share / 100;
        }
        force.max(self.survey.risk(p)).min(500000)
    }
    fn legal(&self, t: &Turn, from: Cell, p: Cell) -> bool {
        p.d(self.goal) >= 14 * 14 && self.safe(t, p) && self.survey.view.connected(from, p)
    }

    fn shot(&self, t: &Turn, target: Cell, focus: &str) -> Option<Shot> {
        let e = self
            .foes
            .iter()
            .filter(|e| e.seen && !e.stats.naval && e.hp > 0)
            .filter(|e| {
                if focus == "miner" {
                    !e.fixed && e.pos.d(target) <= 81 && t.book.has_role(e.name, UnitRole::Miner)
                } else {
                    e.fixed && e.pos == target
                }
            })
            .min_by_key(|e| (e.pos.d(target), e.pos, e.name))?;
        let weapon = self.tank.hit(&e.stats);
        let forecast = if focus == "miner" && e.pos.d(self.goal) < 14 * 14 {
            // A field anchor can select a different worker on the last
            // leg. Recheck the actual owner and the current association.
            if !thin_supply(t, e.owner) {
                return None;
            }
            let worker = t.intel.targets.iter().find(|w| {
                w.enemy
                    && w.miner
                    && w.center() == e.pos
                    && w.object.code == e.name
                    && text(w.object.raw, "owner") == e.owner
            })?;
            let trace = t.intel.knowledge.current_track(*worker, t.w.frame)?;
            let next = if trace.trail.velocity? == Cell(0, 0) {
                e.pos
            } else {
                crate::memory::projected(trace, t.w.frame, e.stats.speed)?
            };
            if !t.map.atlas.inside(next)
                || !t.map.walk(next)
                || t.map.obstruction(next)
                || !crossing(t, e.pos, next)
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(next))
            {
                return None;
            }
            Some(next)
        } else {
            None
        };
        (weapon.damage > 0 && !weapon.suicide).then_some(Shot {
            forecast,
            aim: e.pos,
            target,
            min: weapon.min,
            range: weapon.range,
            blast: if e.stats.explodes {
                e.stats.death.radius
            } else {
                0
            },
        })
    }

    fn evaluate(
        &self,
        t: &Turn,
        target: Cell,
        value: i32,
        focus: &'static str,
        prior: Option<Duty>,
    ) -> Option<Post> {
        let proposed = self.survey.site(target)?;
        if target.d(t.w.home) < 144 {
            return None;
        }
        let near = prior.filter(|v| v.post.goal == target);
        let forward = near.filter(|v| v.reached.is_some_and(|s| t.w.frame.saturating_sub(s) >= 64));
        let from = forward.map_or(self.origin, |v| v.post.step);
        let shot = if direct(focus) {
            Some(self.shot(t, target, focus)?)
        } else {
            None
        };
        // A valid first leg is insufficient if every possible final stand
        // falls inside a factory reserve, turret or death explosion.
        let at = if let Some(window) = shot {
            let existing = prior
                .filter(|v| v.present > 0 && v.covers(target, focus))
                .map(|v| v.post.step);
            window.find(t.w.home, existing, |p| self.legal(t, from, p))?
        } else if matches!(focus, "field" | "site") {
            towards(target, t.w.home, 3)
        } else {
            target
        };
        // Continue the dispatched detachment only if the same waypoint
        // gives a valid shot on the new contact. The normal threat and
        // budget tests below can still revoke it immediately.
        let linked = prior
            .is_some_and(|v| v.post.goal != target && v.post.step == at && v.covers(target, focus));
        let step = if let Some(v) = near.filter(|_| forward.is_none()) {
            v.post.step
        } else if linked || from.d(at) <= 16 * 16 && crossing(t, from, at) {
            at
        } else {
            let direct = towards(from, at, 14);
            let detour = self.survey.route(at).take(64);
            [direct, towards(from, at, 10)]
                .into_iter()
                .chain(detour)
                .filter(|&q| {
                    (6 * 6..=18 * 18).contains(&from.d(q))
                        && q.d(at) < from.d(at)
                        && crossing(t, from, q)
                        && self.legal(t, from, q)
                })
                .min_by_key(|q| {
                    q.d(at).isqrt() + q.d(direct).isqrt() / 2 + self.survey.risk(*q) / 100
                })?
        };
        if !self.legal(t, from, step) {
            return None;
        }
        let price = self.tank.price;
        let edge = shot.filter(|s| s.forecast.is_some());
        let mut risk = self.risk(t, step).max(proposed.approach / 2);
        if edge.is_some() && step != at {
            risk = risk.max(self.risk(t, at));
        }
        let unknown = if t.map.visible(step) { 0 } else { price };
        let minimum = if direct(focus) {
            risk * 3 / 2 + price + unknown
        } else {
            // A traffic post with no immediately vulnerable income is
            // worth less exposure than a firing position by a refinery.
            risk * 2 + price * 2 + unknown
        }
        .max(price * 4);
        if self.budget < minimum {
            return None;
        }
        let stations = if let Some(window) = edge {
            // Price the final line before spending a leg to get there.
            // The live roster and the actual available spaces are checked
            // again on arrival. Never aim at the projection.
            let mut line = Line {
                slots: [at; 12],
                count: 0,
            };
            for r in 0..=2_i32 {
                for x in -r..=r {
                    for y in -r..=r {
                        if x.abs().max(y.abs()) != r || line.count == line.slots.len() {
                            continue;
                        }
                        let p = Cell(at.0 + x, at.1 + y);
                        if window.covers(t.w.home, p) && self.legal(t, from, p) {
                            line.slots[line.count] = p;
                            line.count += 1;
                        }
                    }
                }
            }
            if line.count < 3 || line.count as i32 * price < minimum {
                return None;
            }
            (step == at).then_some(line)
        } else {
            None
        };
        Some(Post {
            step,
            stations,
            goal: target,
            aim: shot.filter(|_| edge.is_none() || step == at).map(|s| s.aim),
            minimum,
            risk,
            value: value - risk / 2 - proposed.distance * 6,
            focus,
            on_site: 0,
            peak: 0,
            regroup: prior
                .filter(|v| v.reached.is_some() || v.present >= price * 3)
                .map(|v| v.post.step)
                .filter(|&p| {
                    p != step
                        && p.d(self.origin) <= 196
                        && self.legal(t, self.origin, p)
                        && self.risk(t, p) * 2 <= price
                }),
            held: 0,
        })
    }
}
// The regional graph proves connectivity, not that two nearby centers
// are separated by just one leg. A straight line through a lake can send
// the engine's local pathfinder right past the defended side of the lake.
fn crossing(t: &Turn, a: Cell, b: Cell) -> bool {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let n = dx.abs().max(dy.abs());
    if n <= 1 {
        return true;
    }
    let mut last_gap = false;
    for i in 1..n {
        let q = Cell(a.0 + dx * i / n, a.1 + dy * i / n);
        let gap = !t.map.walk(q) || t.map.obstruction(q);
        if gap && last_gap || t.intel.knowledge.hazards.iter().any(|h| h.contains(q)) {
            return false;
        }
        last_gap = gap;
    }
    true
}

fn towards(a: Cell, b: Cell, r: i32) -> Cell {
    let n = a.d(b).isqrt().max(r);
    Cell(a.0 + (b.0 - a.0) * r / n, a.1 + (b.1 - a.1) * r / n)
}

#[derive(Clone, Copy)]
struct Shot {
    forecast: Option<Cell>,
    aim: Cell,
    target: Cell,
    min: i32,
    range: i32,
    blast: i32,
}

impl Shot {
    fn covers(self, home: Cell, p: Cell) -> bool {
        if p.d(self.target) > 64 || p.d(self.aim) > 64 || p.d(home) >= self.aim.d(home) {
            return false;
        }
        let hit = |q| {
            let d = point(p).distance(point(q));
            d > self.blast && d >= self.min && d <= self.range
        };
        hit(self.aim) && self.forecast.is_none_or(hit)
    }

    fn find(
        self,
        home: Cell,
        previous: Option<Cell>,
        legal: impl Fn(Cell) -> bool,
    ) -> Option<Cell> {
        let in_band = |p| self.covers(home, p);
        let ideal = firing_post(self.aim, home, self.range, self.blast);
        if let Some(p) = previous
            .into_iter()
            .chain(ideal)
            .find(|&p| in_band(p) && legal(p))
        {
            return Some(p);
        }
        // Only search the supply-facing half of the tactical focus disk.
        // Try cells closest to the preferred standoff first. Avoid a full
        // route/risk query for every cell, especially in large armies.
        let r = (self.range / SCALE).min(8);
        let center = ideal.unwrap_or_else(|| towards(self.aim, home, r));
        let mut flank = Vec::new();
        for x in -r..=r {
            for y in -r..=r {
                let p = Cell(self.aim.0 + x, self.aim.1 + y);
                if in_band(p) && Some(p) != previous && Some(p) != ideal {
                    flank.push(p);
                }
            }
        }
        flank.sort_unstable_by_key(|&p| (p.d(center), p.d(home), p));
        flank.into_iter().find(|&p| legal(p))
    }
}

fn firing_post(target: Cell, home: Cell, range: i32, blast: i32) -> Option<Cell> {
    let stand = (range / SCALE - 2).clamp(2, 6);
    if blast <= 0 {
        return Some(towards(target, home, stand));
    }
    // Parking on the producer makes its destruction cost more than it
    // earns. Check actual cell distances after rounding a diagonal.
    let aim = towards(target, home, range / SCALE);
    (-1..=1)
        .flat_map(|x| (-1..=1).map(move |y| Cell(aim.0 + x, aim.1 + y)))
        .filter(|&p| {
            let d = point(p).distance(point(target));
            blast < d && d <= range && p.d(home) < target.d(home)
        })
        .max_by_key(|&p| (p.d(target), Reverse(p.d(home))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_worker_can_be_covered_from_the_flank_but_not_through_a_factory() {
        let home = Cell(40, 90);
        let step = Cell(77, 31);
        let near = Cell(81, 30);
        let worker = Shot {
            forecast: None,
            target: near,
            aim: Cell(79, 29),
            min: 0,
            range: 5 * SCALE,
            blast: 0,
        };
        let protected = |p: Cell| [Cell(90, 40), Cell(90, 47)].iter().all(|q| p.d(*q) >= 196);
        assert_eq!(worker.find(home, Some(step), protected), Some(step));
        let flank = worker.find(home, None, |p| p == step && protected(p));
        assert_eq!(flank, Some(step));
        let base = Cell(90, 33);
        let refinery = Shot {
            target: base,
            aim: base,
            range: 8 * SCALE,
            ..worker
        };
        assert_eq!(refinery.find(home, Some(step), protected), None);
        for shot in [
            Shot {
                min: 3 * SCALE,
                ..worker
            },
            Shot {
                blast: 3 * SCALE,
                ..worker
            },
            Shot {
                range: 2 * SCALE,
                ..worker
            },
            Shot {
                target: Cell(89, 31),
                ..worker
            },
        ] {
            assert_eq!(shot.find(home, Some(step), |p| p == step), None);
        }
        assert_eq!(worker.find(home, Some(step), |_| false), None);
    }

    #[test]
    fn a_producer_is_in_gun_range_but_the_post_is_outside_the_blast() {
        let target = Cell(50, 50);
        let range = SCALE * 23 / 4;
        for home in [Cell(10, 50), Cell(21, 20), Cell(71, 82), Cell(13, 57)] {
            let post = firing_post(target, home, range, 4 * SCALE).unwrap();
            assert!((17..=33).contains(&target.d(post)), "{home:?} {post:?}");
            assert!(home.d(post) < home.d(target), "{home:?} {post:?}");
        }
        let home = Cell(10, 50);
        assert_eq!(firing_post(target, home, 4 * SCALE, 4 * SCALE), None);
        assert_eq!(firing_post(target, home, range, 0), Some(Cell(47, 50)));
    }
}
