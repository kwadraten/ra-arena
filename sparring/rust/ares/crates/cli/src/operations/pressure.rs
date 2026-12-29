//! Occupy successive safe formations along an economic route. This order
//! can neither authorize an assault nor consume a defender or an escort.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Post {
    pub step: Cell,
    pub goal: Cell,
    pub minimum: i32,
    pub risk: i32,
    pub value: i32,
    pub focus: &'static str,
    pub on_site: i32,
    pub peak: i32,
    pub regroup: Option<Cell>,
    pub held: u32,
}

impl Post {
    pub fn diagnostic(self) -> Value {
        json!({"step":[self.step.0,self.step.1],"goal":[self.goal.0,self.goal.1],
               "minimum":self.minimum,"risk":self.risk,"value":self.value,
               "focus":self.focus,"present":self.on_site,"sent_power":self.peak,"held":self.held})
    }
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
        let prior = self
            .duty
            .filter(|v| v.post.step == post.step && v.post.goal == post.goal);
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
            let reached = arrived.then(|| prior.and_then(|p| p.reached).unwrap_or(now));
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
                } else {
                    continue;
                };
            if e.pos.d(self.goal) >= 14 * 14 {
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
        let at = match focus {
            "producer" | "miner" => {
                // Stay on the supply side, with the exposed asset already
                // within the reference vehicle's ordinary range.
                let (range, blast) = self
                    .foes
                    .iter()
                    .find(|e| e.fixed && e.seen && e.pos == target && e.stats.explodes)
                    .map_or((self.tank.primary.range, 0), |e| {
                        (self.tank.hit(&e.stats).range, e.stats.death.radius)
                    });
                firing_post(target, t.w.home, range, blast)?
            }
            "field" | "site" => towards(target, t.w.home, 3),
            _ => target,
        };
        let step = if let Some(v) = near.filter(|_| forward.is_none()) {
            v.post.step
        } else if from.d(at) <= 16 * 16 && crossing(t, from, at) {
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
                        && self.safe(t, q)
                })
                .min_by_key(|q| {
                    q.d(at).isqrt() + q.d(direct).isqrt() / 2 + self.survey.risk(*q) / 100
                })?
        };
        if !self.safe(t, step)
            || step.d(self.goal) < 14 * 14
            || !self.survey.view.connected(from, step)
        {
            return None;
        }
        let price = self.tank.price;
        let risk = self.risk(t, step).max(proposed.approach / 2);
        let unknown = if t.map.visible(step) { 0 } else { price };
        let minimum = if matches!(focus, "producer" | "miner") {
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
        Some(Post {
            step,
            goal: target,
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
                        && self.safe(t, p)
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
