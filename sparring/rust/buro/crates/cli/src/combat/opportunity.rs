//! A short, revocable firing window for idle ground vehicles before muster.
//! All admission tests use this turn's offers. Remember the site, never an alias.
use super::*;

#[derive(Clone)]
pub(super) struct Window {
    origin: Cell,
    site: Cell,
    owner: String,
    code: String,
    hp: i32,
    since: u32,
}
impl Window {
    fn matches(&self, e: Target) -> bool {
        self.site == e.center()
            && self.owner == text(e.object.raw, "owner")
            && self.code == e.object.code
    }
}

#[derive(Default)]
pub(super) struct Pending {
    orders: BTreeMap<Actor, (String, Window)>,
    checked: usize,
}

#[derive(Default)]
pub(super) struct Windows(pub(super) BTreeMap<Actor, Window>);

impl Windows {
    pub(super) fn submitted(&mut self, t: &Turn, pending: &mut Pending, orders: &[String]) {
        self.0.retain(|&id, x| {
            t.ids.get(id).is_some_and(|u| {
                t.w.frame.saturating_sub(x.since) <= 512
                    && !orders.iter().any(|key| {
                        key.split(':').nth(3) == Some(u.id)
                            || t.w.actions(u).any(|o| o["id"] == *key)
                    })
            })
        });
        for (id, (key, window)) in std::mem::take(&mut pending.orders) {
            if orders.contains(&key) {
                self.0.insert(id, window);
            }
        }
    }
}

// Project a straight approach in cells. Walking a longer or unobserved
// detour is not part of the offer. Recheck even when already firing.
fn approach(t: &Turn, u: Object, s: Stats, c: OptionHit) -> Option<(Cell, i32)> {
    let slot = s.selected(&c.t.stats)?;
    if slot.effect != Effect::Damage
        || slot.inaccurate
        || slot.spawner
        || c.h.suicide
        || c.h.damage <= 0
        || c.h.reload <= 0
    {
        return None;
    }
    let at = c.t.center();
    let size = c.t.stats.footprint;
    let (d, gap) = siege::structure_distance(u.pos, at, size, slot.arcing, c.h.range);
    if d < c.h.min || gap > 6 * SCALE || gap > 100 * s.speed || t.intel.knowledge.avoid(u.pos, at) {
        return None;
    }
    let mut p = u.pos;
    for _ in 0..=7 {
        let (distance, left) = siege::structure_distance(p, at, size, slot.arcing, c.h.range);
        if distance < c.h.min || t.intel.pressure(p) > 0 {
            return None;
        }
        if left == 0 {
            let travel = (point(u.pos).distance(point(p)) + s.speed - 1) / s.speed;
            return Some((p, travel));
        }
        let x = (at.0 + size.0 / 2 - p.0).signum();
        let y = (at.1 + size.1 / 2 - p.1).signum();
        let next = Cell(p.0 + x, p.1 + y);
        if !t.map.can_cross(p, next)
            || t.map.obstruction(next)
            || [
                Cell(next.0 + 1, next.1),
                Cell(next.0 - 1, next.1),
                Cell(next.0, next.1 + 1),
                Cell(next.0, next.1 - 1),
            ]
            .iter()
            .any(|&q| !t.map.visible(q))
            || t.w.bases.iter().any(|b| b.pos == next)
            || t.intel.targets.iter().any(|e| {
                let q = e.center();
                e.stats.building
                    && (0..e.stats.footprint.0).contains(&(next.0 - q.0))
                    && (0..e.stats.footprint.1).contains(&(next.1 - q.1))
            })
        {
            return None;
        }
        p = next;
    }
    None
}

// Earliest arrival at any point of the approach or the reversed exit.
// Use the defender's actual target class, including AA-only and control.
struct Path {
    from: Cell,
    to: Cell,
    unit: Stats,
}
impl Path {
    fn eta(&self, pos: Cell, s: Stats, age: i32) -> i32 {
        let h = s.hit(&self.unit);
        let mut reach = if h.damage > 0 || s.can_control(&self.unit) || s.can_parasite(&self.unit) {
            s.selected(&self.unit).map_or(0, |p| p.range)
        } else {
            0
        };
        let mut minimum = h.min;
        if s.building
            && s.secondary.ground
            && s.secondary.damage(&self.unit) > 0
            && s.secondary.range > reach
        {
            reach = s.secondary.range;
            minimum = s.secondary.min;
        }
        if s.bunker || s.can_occupy || s.gunner || s.deployer || s.demolition || s.primary.spawner {
            reach = reach.max(if s.bunker || s.deployer || s.primary.spawner {
                12 * SCALE
            } else {
                7 * SCALE
            });
            minimum = 0;
        }
        if reach == 0 {
            return i32::MAX;
        }
        let (w, h) = s.footprint;
        let mut center = point(pos);
        if s.building {
            center.0 += (w - 1) * SCALE / 2;
            center.1 += (h - 1) * SCALE / 2;
        }
        let (dx, dy) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let count = dx.abs().max(dy.abs()).max(1);
        let mut earliest = i32::MAX;
        for i in 0..=count {
            let at = buro_search::Point(
                self.from.0 * SCALE + dx * SCALE * i / count,
                self.from.1 * SCALE + dy * SCALE * i / count,
            );
            let d = center.distance(at);
            let gap = (d - reach).max(minimum - d) - SCALE;
            if gap <= 0 {
                return 0;
            }
            if s.speed > 0 {
                earliest = earliest.min((gap / s.speed - age).max(0));
            }
        }
        earliest
    }
    fn clear(&self, t: &Turn, horizon: i32, worker: Option<&str>) -> bool {
        if t.intel.targets.len() > 160 || t.intel.knowledge.contacts.len() >= 512 {
            return false;
        }
        for e in t.intel.targets.iter().filter(|e| e.enemy) {
            // Only the current worker's own return fire has been priced by
            // the raider. A producer, a second miner and every guard count.
            if e.miner && worker == Some(e.object.id) {
                continue;
            }
            if !t.book.known(e.object.code) || self.eta(e.center(), e.stats, 0) <= horizon {
                return false;
            }
            if let Some((unit, delay)) = siege::producer(t, *e)
                && self.eta(e.center(), unit, 0).saturating_add(delay) <= horizon
            {
                return false;
            }
        }
        for c in &t.intel.knowledge.contacts {
            let age = t.w.frame.saturating_sub(c.seen);
            if age == 0 || !c.fixed && age > 192 || c.quality < 30 {
                continue;
            }
            let s = t.book.get(&c.code, &c.category, 0, None);
            if !t.book.known(&c.code) || self.eta(c.cell, s, age.min(192) as i32) <= horizon {
                return false;
            }
        }
        true
    }
}

fn exposure(travel: i32, ready: i32, exit: i32) -> i32 {
    travel.max(ready) + 32 + exit + 48
}

impl Turn<'_, '_> {
    /// Guard and relief estimate for the approach to firing range and
    /// the way back. This grants neither a route nor an attack order.
    pub(crate) fn pressure_path(
        &self,
        from: Cell,
        unit: Stats,
        goal: Cell,
        target: Target,
        ready: i32,
        exit: i32,
    ) -> bool {
        let hit = unit.hit(&target.stats);
        if unit.speed <= 0 || hit.damage <= 0 {
            return false;
        }
        let origin = point(from);
        let gap = (origin.distance(point(goal)) - hit.range).max(0);
        let p = origin.toward(point(goal), gap);
        let to = Cell((p.0 + SCALE / 2) / SCALE, (p.1 + SCALE / 2) / SCALE);
        let travel = (gap + unit.speed - 1) / unit.speed;
        Path { from, to, unit }.clear(
            self,
            exposure(travel, ready, travel.max(exit)),
            target.miner.then_some(target.object.id),
        )
    }
}

impl Combat {
    pub(super) fn opportunity<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        f: &Fighter<'a>,
        report: &mut Report,
        out: &mut Plan<'a>,
    ) -> bool {
        let (id, u, s) = (f.id, f.u, f.stats);
        let op = &t.intel.directive.operation;
        if !t.policy.knobs.on("opportunity")
            || t.policy.focus != crate::options::Focus::Adaptive
            || op.allocation.now.assault
            || op.recall
            || op.pause
            || t.intel.directive.trade.active()
            || a.site_defense.contains_key(&id)
            || a.psychic.contains_key(&id)
            || a.breaking.contains(&id)
            || a.riders.contains_key(&id)
            || a.rear_alarm.is_some()
            || a.assignments
                .get(&id)
                .is_some_and(|q| !q.awaiting_main() && !q.returning_to_muster())
            || u.category != "vehicle"
            || s.air
            || s.naval
            || s.speed <= 0
            || !(u.can("march") || u.can("stop"))
        {
            return false;
        }
        let prior = self.windows.0.get(&id);
        let mut best = None;
        if !self.rests.contains_key(&id)
            && u.hp.is_some_and(|v| v >= 55)
            && !f
                .targets
                .iter()
                .any(|c| !building(c.t.object) && c.d <= c.h.range + SCALE && c.h.damage > 0)
            && report.windows.orders.len() < 3
            && report.windows.checked < 32
        {
            for &c in f.targets.iter().take(12) {
                if !c.t.enemy
                    || !building(c.t.object)
                    || !c.t.stats.building
                    || c.t.object.hp.is_none()
                    || !matches!(c.intent,Intent::Offered(o) if o["kind"]=="attack")
                    || a.assault_sites.contains(&c.t.center())
                    || c.d > c.h.range + 8 * SCALE
                    || prior.is_some_and(|p| !p.matches(c.t))
                {
                    continue;
                }
                let Some((at, travel)) = approach(t, u, s, c) else {
                    continue;
                };
                if travel > 0 && !u.can("march") {
                    continue;
                }
                let origin = prior.map_or(u.pos, |p| p.origin);
                if origin.d(at) > 64 {
                    continue;
                }
                let exit = (point(at).distance(point(origin)) + s.speed - 1) / s.speed;
                let horizon = exposure(travel, f.ready, exit);
                report.windows.checked += 1;
                if report.windows.checked > 32 {
                    break;
                }
                let path = Path {
                    from: origin,
                    to: at,
                    unit: s,
                };
                if !path.clear(t, horizon, None)
                    || (origin != u.pos
                        && !(Path {
                            from: u.pos,
                            to: at,
                            unit: s,
                        })
                        .clear(t, horizon, None))
                {
                    continue;
                }
                let key = (c.score, Reverse(travel), Reverse(c.t.center()));
                if best.is_none_or(|(old, _)| key > old) {
                    best = Some((key, c));
                }
            }
        }
        if let Some((_, c)) = best {
            let hp = c.t.object.hp.unwrap_or(100);
            let mut window = prior.cloned().unwrap_or_else(|| Window {
                origin: u.pos,
                site: c.t.center(),
                code: c.t.object.code.into(),
                owner: text(c.t.object.raw, "owner").into(),
                hp,
                since: t.w.frame,
            });
            if hp < window.hp {
                window.hp = hp;
                window.since = t.w.frame;
                a.events.push("opportunity_damage");
                a.verified += 1;
            }
            if t.w.frame.saturating_sub(window.since) <= 256 {
                let Intent::Offered(order) = c.intent else {
                    return false;
                };
                a.occupied.insert(id);
                if prior.is_some()
                    && self.last.get(&id).is_some_and(|cmd| {
                        cmd.same(c.t) && t.w.frame.saturating_sub(cmd.frame) < 64
                    })
                {
                    self.windows.0.insert(id, window);
                    return true;
                }
                a.opportunities += 1;
                a.events.push("opportunity_attack");
                report
                    .windows
                    .orders
                    .insert(id, (text(order, "id").to_owned(), window));
                report.claims.push(id);
                report.attacks.insert(id, (c.h, None));
                out.push((171, c.intent));
                return true;
            }
        }
        if let Some(old) = prior {
            let retreat = if u.can("march")
                && u.pos != old.origin
                && t.map.walk(old.origin)
                && !t.intel.knowledge.avoid(u.pos, old.origin)
            {
                Intent::Route(u, old.origin, false)
            } else if u.can("stop") {
                Intent::Stance(u, "stop")
            } else {
                return false;
            };
            a.occupied.insert(id);
            self.rests.insert(id, t.w.frame.saturating_add(80));
            a.interrupted += 1;
            a.events.push("opportunity_release");
            report.claims.push(id);
            out.push((175, retreat));
            return true;
        }
        false
    }
}
