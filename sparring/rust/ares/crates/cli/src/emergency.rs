//! Single-use engineer rescue. The paid wrench can run in parallel until entry.
//!
//! Stock behavior: sim/production/production_repair.rs::engineer_repair sets true
//! and estimated health to live Strength and stops paid repair. world_orders.rs
//! turns a full-health arrival away, otherwise consumes the entrant. Host
//! view.rs offers engineer_repair only on owned structures. actions.rs maps
//! it to CaptureBuilding, with fresh role, relation and action checks.
//!
//! Player leads, not engine evidence:
//! <https://www.ra2.com/information/1195543229914689536> (engineer roles)
//! <https://xwis.net/forums/index.php/topic/150294-possible-to-repair-all-damaged-structures-at-once/>
//! (manual wrench after damage). Neither provides an ETA or a spend threshold.
//!
//! Model: public percent deltas and nearby *capable* attackers do not identify
//! a target lock. Route estimates use the perimeter, not a claimed exact door.
//! Recheck next view. A disappearing engineer alone never earns repair credit.
use crate::{
    combat::{Activity, Turn},
    economy::{BARRACKS, ENGINEER, FACTORY, LAB, REFINERY, YARD},
    execute::{Intent, Plan},
    params::P,
    rules::{Book, Stats},
    world::{Cell, Object, list, text},
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const STEP: u32 = 16;
const MAX_TRAVEL: i32 = 12;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place(Cell, String);

impl Place {
    fn at(o: Object) -> Self {
        Self(o.pos, o.code.to_owned())
    }
    fn matches(&self, o: Object) -> bool {
        o.pos == self.0 && o.code == self.1
    }
}

#[derive(Clone, Copy)]
struct Mark {
    frame: u32,
    hp: i32,
    loss: i64,
}

#[derive(Clone)]
struct Rescue {
    actor: Actor,
    site: Place,
    at: u32,
    last_progress: u32,
    eta: u32,
    gap: i32,
    hp: i32,
    quiet_views: u8,
}

#[derive(Default)]
pub struct Emergency {
    last: Option<u32>,
    marks: BTreeMap<Place, Mark>,
    pending: Option<Rescue>,
    live: Option<Rescue>,
    hold: BTreeMap<Place, u32>,
}

pub(crate) fn importance(code: &str) -> i64 {
    if YARD.contains(&code) {
        5
    } else if code == "GTGCAN" || FACTORY.contains(&code) {
        4
    } else if REFINERY.contains(&code)
        || LAB.contains(&code)
        || matches!(code, "NANRCT" | "GAWEAT" | "NAMISL" | "YAPPET")
    {
        3
    } else if matches!(code, "TESLA" | "ATESLA" | "YAPSYT" | "GAAIRC" | "AMRADR") {
        2
    } else {
        0
    }
}

// Fixed point HP/1000 per frame. Cost mirrors the native sequence of integer divisions,
// then truncating the fraction. Modded, non-per-mille fractional values are approximate.
#[derive(Default, Debug, PartialEq)]
struct Wrench {
    cost: i64,
    step: i64,
    period: i64,
}
impl Wrench {
    fn read(book: &Book, s: Stats) -> Self {
        let step = i64::from(book.repair_step);
        let period = i64::from(book.repair_period);
        if !s.click_repair || step <= 0 || period <= 0 || s.full <= 0 {
            return Self::default();
        }
        let share = i64::from(s.price.max(0)) / (i64::from(s.full) / step).max(1);
        Self {
            step,
            period,
            cost: (share * i64::from(book.repair_percent.max(0)) / 1000).max(1),
        }
    }
    fn rate(&self, cash: i32) -> i64 {
        if self.period <= 0 || i64::from(cash) < self.cost {
            0
        } else {
            self.step * 1000 / self.period
        }
    }
    fn max_paid(&self, delta: u32) -> i64 {
        if self.period <= 0 {
            0
        } else {
            self.step * ((i64::from(delta) + self.period - 1) / self.period)
        }
    }
}
pub(crate) fn installment(book: &Book, s: Stats) -> i32 {
    Wrench::read(book, s).cost.clamp(1, 1000000) as i32
}

fn measured(previous: Option<Mark>, now: u32, hp: i32, full: i32) -> i64 {
    let Some(old) = previous else {
        return 0;
    };
    let elapsed = now.saturating_sub(old.frame);
    if !(1..=48).contains(&elapsed) || old.hp <= hp {
        return 0;
    }
    let loss = i64::from(old.hp - hp) * i64::from(full) * 10 / i64::from(elapsed);
    if old.loss > 0 {
        (loss * 3 + old.loss) / 4
    } else {
        loss
    }
}

// Maximum plausible nearby damage source. Do not assign every visible unit
// to every damaged structure or double-count the measured historical slope.
fn pressure(t: &Turn, b: Object, s: Stats) -> i64 {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && t.book.known(e.object.code))
        .filter_map(|e| {
            let hit = e.stats.hit(&s);
            let reach =
                (hit.range / 256).clamp(0, 128) + s.footprint.0.max(s.footprint.1).clamp(1, 6);
            let min = (hit.min / 256).clamp(0, 129);
            if hit.damage <= 0
                || hit.reload <= 0
                || !(min * min..=reach * reach).contains(&b.pos.d(e.center()))
            {
                return None;
            }
            Some(i64::from(hit.damage) * i64::from(hit.burst.max(1)) * 1000 / i64::from(hit.reload))
        })
        .max()
        .unwrap_or_default()
}

fn gap(from: Cell, anchor: Cell, shape: (i32, i32)) -> i32 {
    let dx = (anchor.0 - from.0)
        .max(from.0 - anchor.0 - shape.0.clamp(1, 32) + 1)
        .max(0);
    let dy = (anchor.1 - from.1)
        .max(from.1 - anchor.1 - shape.1.clamp(1, 32) + 1)
        .max(0);
    dx + dy
}

fn gate_walk(t: &Turn, start: Cell, b: Object, s: Stats) -> Option<i32> {
    let dist = |q| gap(q, b.pos, s.footprint);
    if dist(start) > MAX_TRAVEL || t.intel.knowledge.avoid(start, b.pos) {
        return None;
    }
    // Adjacent entry has no intermediate land cell. Existing action required independently.
    if dist(start) <= 1 {
        return Some(1);
    }
    let mut blocked = BTreeSet::new();
    for &other in
        t.w.bases
            .iter()
            .filter(|o| o.id != b.id && start.d(o.pos) < 26 * 26)
    {
        let shape = t.book.profile(other).footprint;
        for dx in 0..shape.0.clamp(1, 10) {
            for dy in 0..shape.1.clamp(1, 10) {
                blocked.insert(Cell(other.pos.0 + dx, other.pos.1 + dy));
            }
        }
    }
    for v in list(t.w.view, "terrain").iter().take(4096) {
        if (!text(v, "object").is_empty() || !text(v, "overlay").is_empty())
            && let Some(p) = Cell::at(v)
        {
            blocked.insert(p);
        }
    }
    blocked.extend(t.w.targets.values().map(|o| o.pos));
    let mut seen = BTreeSet::from([start]);
    let mut queue = VecDeque::from([(start, 0)]);
    while let Some((p @ Cell(x, y), steps)) = queue.pop_front() {
        if dist(p) <= 1 {
            return Some(steps + 1);
        }
        if steps + 1 >= MAX_TRAVEL {
            continue;
        }
        for q in [
            Cell(x + 1, y),
            Cell(x, y + 1),
            Cell(x - 1, y),
            Cell(x, y - 1),
        ] {
            if !blocked.contains(&q) && t.map.can_cross(p, q) && seen.insert(q) {
                queue.push_back((q, steps + 1));
            }
        }
    }
    None
}

fn arrival(steps: i32, speed: i32) -> Option<u32> {
    if !(1..=MAX_TRAVEL).contains(&steps) || !(1..=255).contains(&speed) {
        return None;
    }
    // One command interval + walk + one short entry/turn allowance.
    Some(STEP + (steps * 256 + speed - 1) as u32 / speed as u32 + 8)
}

#[derive(Clone, Copy)]
struct Window {
    hp: i32,
    eta: u32,
    net: i64,
    cost: i64,
    value: i64,
    priority: i64,
    full: i32,
}

impl Window {
    fn score(self) -> Option<i64> {
        let Self {
            hp,
            eta,
            net,
            cost,
            value,
            priority,
            full,
        } = self;
        if net <= 0
            || !(1..=70).contains(&hp)
            || full <= 1
            || cost <= 0
            || value <= 0
            || priority < 2
        {
            return None;
        }
        let remaining = i64::from(full) * i64::from((hp - 1).max(0)) * 10;
        let life = remaining / net;
        // Reject equality. One more observation step is needed as slack.
        if life <= i64::from(eta + STEP) || life > i64::from(eta) + 480 {
            return None;
        }
        // Value current damage only. Otherwise the more distant engineer
        // "saves" more projected damage than a closer one at the same price.
        let saved = value * i64::from(100 - hp) / 100;
        if saved <= cost {
            return None;
        }
        Some(
            (saved - cost) * priority + (500 - life + i64::from(eta)).clamp(0, 500)
                - i64::from(eta) * 3,
        )
        .filter(|v| *v > 0)
    }
}

fn assess(t: &Turn, b: Object, st: Stats, eta: u32, cost: i64, loss: i64) -> Option<i64> {
    let hp = b.hp?;
    let threat = pressure(t, b, st);
    let cash = t.w.cash.unwrap_or(0);
    let paid = Wrench::read(t.book, st);
    let possible = paid.rate(cash);
    // Observed HP is already net of any running repairs. Without damage
    // history, require credible pressure beyond the affordable wrench rate.
    if loss == 0 && (threat <= possible || hp > 45) {
        return None;
    }
    if loss > 0 && loss <= possible && threat <= possible {
        return None;
    }
    if possible > 0
        && paid.max_paid(eta) * 100 >= i64::from(st.full) * i64::from(100 - hp)
        && threat == 0
    {
        return None;
    }
    let net = if loss > 0 { loss } else { threat };
    Window {
        hp,
        eta,
        net,
        cost,
        value: i64::from(st.price),
        priority: importance(b.code),
        full: st.full,
    }
    .score()
}

pub fn needs(t: &Turn) -> Vec<(u8, &'static str)> {
    let w = t.w;
    if w.cash.unwrap_or(0) < 1400
        || w.surplus.is_none_or(|x| x < 0)
        || w.bases.len() > 192
        || t.intel.targets.len() > 256
        || w.units.iter().any(|&o| t.book.profile(o).engineer)
        || list(w.view, "production")
            .iter()
            .any(|p| text(p, "category") == "infantry")
    {
        return vec![];
    }
    let Some(&code) = ENGINEER.iter().find(|&&c| {
        w.offers
            .iter()
            .any(|a| a["kind"] == "produce" && a["type"] == c)
    }) else {
        return vec![];
    };
    let engineer = t.book.get(code, "infantry", 0, None);
    let count = w.count(BARRACKS);
    let Some(train) = t.book.duration(engineer, count) else {
        return vec![];
    };
    if !engineer.engineer
        || !engineer.cost_known
        || engineer.price <= 0
        || w.cash.unwrap_or(0)
            < engineer
                .price
                .saturating_add(t.policy.knobs.get(P::EmergencyEngineerReserve))
    {
        return vec![];
    }
    for &b in w
        .bases
        .iter()
        .filter(|b| importance(b.code) >= 4 && b.hp.is_some_and(|hp| hp <= 45))
        .take(8)
    {
        let stats = t.book.profile(b);
        for &r in w
            .bases
            .iter()
            .filter(|r| BARRACKS.contains(&r.code))
            .take(4)
        {
            let Some(hops) = gate_walk(t, r.pos, b, stats) else {
                continue;
            };
            // A barracks origin is not an exit. Allow for the unknown production exit.
            let Some(eta) = arrival(hops.max(1) + 2, engineer.speed) else {
                continue;
            };
            if stats.cost_known
                && assess(
                    t,
                    b,
                    stats,
                    eta + train.max(0) as u32,
                    i64::from(engineer.price),
                    0,
                )
                .is_some()
            {
                return vec![(225, code)];
            }
        }
    }
    vec![]
}

fn committed(out: &Plan, u: Object, b: Object) -> bool {
    out.iter().any(|(_, action)| match action {
        Intent::Offered(a) => {
            text(a, "unit") == u.id
                || text(a, "target") == u.id
                || (text(a, "unit") == b.id
                    && matches!(text(a, "kind"), "sell" | "undeploy" | "deploy"))
        }
        Intent::Route(o, ..) | Intent::Stance(o, ..) => o.id == u.id,
        Intent::Interact(o, _, d) => o.id == u.id || d.id == u.id,
        Intent::Drop(..) => false,
    })
}

fn exposed(t: &Turn, u: Object, s: Stats) -> bool {
    let Some(hp) = u.hp else {
        return true;
    };
    hp <= 25
        || t.intel.targets.iter().filter(|e| e.enemy).any(|e| {
            let d = e.center().d(u.pos);
            if d > 32 * 32 {
                return false;
            }
            let h = e.stats.hit(&s);
            (d <= 2 && e.stats.crush && s.crushable)
                || (h.damage > 0
                    && d <= (h.range / 256).clamp(0, 32).pow(2)
                    && d >= (h.min / 256).clamp(0, 32).pow(2)
                    && i64::from(h.damage) * 100 >= i64::from(s.full) * i64::from(hp))
        })
}

impl Emergency {
    fn monitor<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let Some(mut m) = self.live.take() else {
            return;
        };
        let now = t.w.frame;
        let elapsed = now.saturating_sub(m.at);
        let u = t.ids.get(m.actor);
        let target = t.w.bases.iter().copied().find(|&o| m.site.matches(o));
        let event = if let Some(b) = target {
            let hp = b.hp.unwrap_or_default();
            let st = t.book.profile(b);
            let rise = i64::from(hp - m.hp) * i64::from(st.full) / 100;
            if u.is_none()
                && hp >= 90
                && hp - m.hp >= 25
                && (m.gap <= 2 || elapsed + STEP >= m.eta)
                && rise > Wrench::read(t.book, st).max_paid(elapsed) + i64::from(st.full / 100)
            {
                tasks.verified += 1;
                tasks.events.push("rescue_recovery_observed");
                self.hold.insert(m.site, now.saturating_add(64));
                return;
            }
            if hp >= 100 {
                "rescue_recovered_other"
            } else if let Some(o) = u {
                let gap = gap(o.pos, b.pos, st.footprint);
                if gap < m.gap {
                    m.last_progress = now;
                    m.gap = gap;
                }
                // An exposed engineer is a poor *new* dispatch, but stopping
                // one already on the way leaves it in danger and cancels entry.
                // A single 5%-wide public health bucket can also be paid repair.
                // Require three adjacent quiet views above the dispatch band.
                let previous = self.marks.get(&m.site);
                let safe = hp >= 75 && hp >= m.hp + 15 && pressure(t, b, st) == 0;
                m.quiet_views = if !safe {
                    0
                } else if previous
                    .is_some_and(|old| now.saturating_sub(old.frame) == STEP && hp >= old.hp)
                {
                    m.quiet_views.saturating_add(1)
                } else if previous.is_some_and(|old| hp < old.hp) {
                    0
                } else {
                    1
                };
                // The cell gap cannot show turning, movement along a foundation,
                // or waiting for the entrance. Keep ordinary transit bounded.
                let grace = if gap <= 2 { 12 * STEP } else { 5 * STEP };
                let stalled =
                    elapsed > m.eta + 12 * STEP || now.saturating_sub(m.last_progress) >= grace;
                if tasks.occupied.contains(&m.actor)
                    || tasks.riders.contains_key(&m.actor)
                    || committed(out, o, b)
                    || !t.book.profile(o).engineer
                {
                    "rescue_preempted"
                } else if stalled || m.quiet_views >= 3 {
                    // Revoking a reservation alone will not cancel an engine
                    // mission. Request a stop once only when currently legal.
                    if let Some(stop) = t.w.actions(o).find(|a| a["kind"] == "stop") {
                        tasks.occupied.insert(m.actor);
                        out.push((248, Intent::Offered(stop)));
                    } else if o.can("stop") {
                        tasks.occupied.insert(m.actor);
                        out.push((248, Intent::Stance(o, "stop")));
                    }
                    if stalled {
                        "rescue_stalled"
                    } else {
                        "rescue_reassessed"
                    }
                } else {
                    tasks.occupied.insert(m.actor);
                    self.live = Some(m);
                    return;
                }
            } else {
                "rescue_lost"
            }
        } else {
            "rescue_target_missing"
        };
        tasks.events.push(event);
        tasks.interrupted += 1;
        self.hold.insert(m.site, now.saturating_add(96));
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let now = w.frame;
        if self.last == Some(now) {
            return;
        }
        if self.last.is_some_and(|last| now < last || now - last > 64) {
            *self = Self::default();
        }
        self.last = Some(now);
        self.pending = None;
        self.hold.retain(|_, until| *until > now);
        self.monitor(t, tasks, out);
        let previous = std::mem::take(&mut self.marks);
        if w.bases.len() > 192 || w.units.len() > 512 || t.intel.targets.len() > 256 {
            return;
        }
        let mut sites = BTreeMap::new();
        for &b in &w.bases {
            let Some(hp) = b.hp else {
                continue;
            };
            if importance(b.code) == 0 || !t.book.known(b.code) {
                continue;
            }
            let st = t.book.profile(b);
            if !st.cost_known {
                continue;
            }
            let site = Place::at(b);
            let loss = measured(previous.get(&site).copied(), now, hp, st.full);
            if (1..=70).contains(&hp) && !self.hold.contains_key(&site) {
                sites.insert(b.id, (b, st, loss, hp));
            }
            self.marks.insert(
                site,
                Mark {
                    frame: now,
                    hp,
                    loss,
                },
            );
        }
        if self.live.is_some() || sites.is_empty() {
            return;
        }
        let mut best = None;
        let mut paths = 0;
        'units: for &u in &w.units {
            let es = t.book.profile(u);
            if !es.engineer || !es.cost_known || es.price <= 0 {
                continue;
            }
            let actor = t.ids.id(u);
            if tasks.occupied.contains(&actor)
                || tasks.riders.contains_key(&actor)
                || exposed(t, u, es)
            {
                continue;
            }
            let oil = w.actions(u).any(|a| {
                a["kind"] == "capture"
                    && w.targets
                        .get(text(a, "target"))
                        .is_some_and(|o| o.code == "CAOILD" && u.pos.d(o.pos) <= 4)
            });
            for a in w.actions(u).filter(|a| a["kind"] == "engineer_repair") {
                let Some(&(b, st, loss, hp)) = sites.get(text(a, "target")) else {
                    continue;
                };
                if committed(out, u, b) || gap(u.pos, b.pos, st.footprint) > MAX_TRAVEL {
                    continue;
                }
                if paths >= 24 {
                    break 'units;
                }
                paths += 1;
                let Some(steps) = gate_walk(t, u.pos, b, st) else {
                    continue;
                };
                let Some(eta) = arrival(steps, es.speed) else {
                    continue;
                };
                let cost = i64::from(es.price)
                    + if oil && !YARD.contains(&b.code) {
                        700
                    } else {
                        0
                    };
                let Some(score) = assess(t, b, st, eta, cost, loss) else {
                    continue;
                };
                if best.as_ref().is_none_or(|&(old, _, _)| score > old) {
                    best = Some((
                        score,
                        a,
                        Rescue {
                            actor,
                            site: Place::at(b),
                            at: now,
                            last_progress: now,
                            eta,
                            gap: gap(u.pos, b.pos, st.footprint),
                            hp,
                            quiet_views: 0,
                        },
                    ));
                }
            }
        }
        if let Some((_, a, m)) = best {
            tasks.events.push("rescue_claim");
            tasks.opportunities += 1;
            tasks.occupied.insert(m.actor);
            out.push((248, Intent::Offered(a)));
            self.pending = Some(m);
        }
    }

    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        let Some(m) = self.pending.take() else {
            return;
        };
        if m.at != t.w.frame {
            return;
        }
        let Some(u) = t.ids.get(m.actor) else {
            return;
        };
        let Some(b) = t.w.bases.iter().find(|&&o| m.site.matches(o)) else {
            return;
        };
        if t.w.actions(u).any(|a| {
            a["kind"] == "engineer_repair"
                && a["target"] == b.id
                && orders.iter().any(|id| text(a, "id") == id)
        }) {
            self.live = Some(m);
        }
    }
}

#[cfg(test)]
mod tests;
