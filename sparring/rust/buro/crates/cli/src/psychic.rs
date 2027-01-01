//! Controller survival, occupancy and reversible asset transfers. The public
//! view provides no controller ID. Links are hypotheses inferred from unique
//! ownership changes, separate from durable production and command authority.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Effect, Stats},
    strategic::{Target, point, price},
    world::*,
};
use buro_search::SCALE;
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
mod position;
mod pulse;
#[cfg(test)]
mod tests;

fn worth(s: Stats, health: i32) -> i32 {
    let h = health.clamp(1, 100);
    crate::valuation::strength(s, h).min(price(s) * h / 100)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Host {
    Unit(Actor),
    Site(Cell),
}
impl Host {
    pub fn owned(t: &Turn, u: Object) -> Self {
        if t.w.bases.iter().any(|b| b.id == u.id) {
            Self::Site(u.pos)
        } else {
            Self::Unit(t.ids.id(u))
        }
    }
    fn find<'a>(self, t: &Turn<'_, 'a>) -> Option<Object<'a>> {
        match self {
            Self::Unit(id) => t.ids.get(id),
            Self::Site(p) => t.w.bases.iter().copied().find(|o| o.pos == p),
        }
    }
}
#[derive(Clone, Copy)]
struct Bond {
    holder: Host,
    subject: Host,
    estimate: i32,
}
#[derive(Default)]
pub struct Links {
    bonds: Vec<Bond>,
    pub reversible: BTreeSet<Actor>,
    pub sites: BTreeSet<Cell>,
    pub reversible_cells: BTreeSet<(Cell, String)>,
    pub held: BTreeMap<Host, usize>,
    pub value: i32,
}
impl Links {
    pub fn count(&self, host: Host) -> usize {
        self.held.get(&host).copied().unwrap_or(0)
    }
    pub fn associated(&self, holder: Host, subject: Host) -> bool {
        if let (Host::Unit(a), Host::Unit(b)) = (holder, subject) {
            return self.controller(b) == Some(a);
        }
        self.bonds
            .iter()
            .any(|b| b.holder == holder && b.subject == subject)
    }
    pub fn controller(&self, id: Actor) -> Option<Actor> {
        self.bonds.iter().find_map(|b| match (b.holder, b.subject) {
            (Host::Unit(k), Host::Unit(j)) if j == id => Some(k),
            _ => None,
        })
    }
    pub fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"estimatedValue":self.value,"hypotheses":self.bonds.iter()
            .map(|b|(format!("{:?}",b.holder),format!("{:?}",b.subject),b.estimate)).collect::<Vec<_>>()})
    }
}
#[derive(Clone)]
struct Contact {
    holder: Host,
    kind: String,
    site: bool,
    at: Cell,
    issued: bool,
}
#[derive(Default)]
pub struct Command {
    frame: Option<u32>,
    candidates: Vec<Contact>,
    bonds: Vec<Bond>,
    last: BTreeMap<Host, u32>,
    pulses: BTreeMap<Actor, u32>,
    before: BTreeMap<Host, (Cell, String)>,
}
fn in_range(s: Stats, u: Object, e: Target) -> bool {
    let d = crate::calibration::distance(u, e);
    (s.primary.min..=s.primary.range).contains(&d)
}
fn capacity(s: Stats) -> usize {
    usize::from(s.control_slots)
}
fn operational(t: &Turn, u: Object) -> bool {
    let s = t.book.profile(u);
    s.control_slots > 0
        && s.primary.effect == Effect::Control
        && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
}

impl Command {
    /// Permit a single extra in-place response after a confirmed transfer.
    /// The ordinary overload rule remains the default when we cannot bound
    /// passive acquisition before the next 16-frame decision.
    fn follow_window(&self, t: &Turn, u: Object, s: Stats, host: Host) -> bool {
        let links = &t.intel.knowledge.links;
        let n = links.count(host);
        let reload = s.primary.reload;
        if !t.policy.knobs.on("mind-follow")
            || t.policy.crates
            || t.ids.elapsed != 16
            || n != 1
            || !s.primary.infinite
            || s.primary.burst != 1
            || !s.primary.inviso
            || reload <= 0
            || n + 1 + 16 / reload as usize > capacity(s)
            || u.hp != Some(100)
            || self
                .last
                .get(&host)
                .is_none_or(|&at| t.w.frame.checked_sub(at) != Some(16))
        {
            return false;
        }
        let mut exposure = 0;
        for e in t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && u.pos.d(e.center()) <= 24 * 24)
            .take(48)
        {
            let h = e.stats.hit(&s);
            let d = crate::calibration::distance(u, *e);
            if e.stats.can_parasite(&s) || e.stats.can_control(&s) {
                return false;
            }
            if h.damage > 0 && d >= h.min && d <= h.range + e.stats.speed * 16 {
                let count = 1 + 16 / h.reload.max(1);
                exposure += i64::from(h.damage) * i64::from(count);
            }
        }
        exposure * 4 <= i64::from(s.hp(u)) * 3
    }

    fn screened_response(&self, t: &Turn, u: Object, s: Stats, e: Target) -> bool {
        let h = e.stats.hit(&s);
        let d = crate::calibration::distance(u, e);
        if h.damage <= 0
            || !(h.min..=h.range).contains(&d)
            || e.stats.building
            || e.stats.air
            || worth(e.stats, e.object.hp.unwrap_or(100)) < worth(s, 100) / 3
        {
            return false;
        }
        t.ids.units.iter().take(512).any(|(&id, &o)| {
            crate::economy::TANK.contains(&o.code)
                && o.hp.is_some_and(|v| v >= 60)
                && o.pos.d(u.pos) <= 36
                && o.pos.d(e.center()) < u.pos.d(e.center())
                && !t.intel.knowledge.links.reversible.contains(&id)
                && self.before.contains_key(&Host::Unit(id))
        })
    }

    pub fn observe(&mut self, t: &Turn) -> Links {
        let now = t.w.frame;
        if self.frame.is_none_or(|n| now <= n || now - n > 32) {
            *self = Self::default();
        }
        self.frame = Some(now);
        self.pulses
            .retain(|&id, until| now < *until && t.ids.get(id).is_some());
        self.last
            .retain(|&id, at| id.find(t).is_some() && now.saturating_sub(*at) < 1024);
        self.bonds.retain_mut(|b| {
            let Some(c) = b.holder.find(t) else {
                return false;
            };
            let Some(u) = b.subject.find(t) else {
                return false;
            };
            if !self
                .before
                .get(&b.subject)
                .is_some_and(|(_, code)| code == u.code)
                || !self
                    .before
                    .get(&b.holder)
                    .is_some_and(|(_, code)| code == c.code)
            {
                return false;
            }
            // Net reversible value follows current HP. Neither current
            // ownership nor an inferred link is a permanent cash receipt.
            b.estimate = price(t.book.profile(u)) * u.hp.unwrap_or(100) / 100;
            let limit = t.book.profile(c).control_limit;
            operational(t, c) && (limit <= 0 || point(c.pos).distance(point(u.pos)) <= limit)
        });
        let missing = self
            .before
            .iter()
            .filter_map(|(&host, (p, code))| {
                let known = host.find(t).is_some_and(|u| u.code == code);
                (!known).then_some((*p, code))
            })
            .collect::<Vec<_>>();
        let mut claimed = self
            .bonds
            .iter()
            .map(|b| b.subject)
            .collect::<BTreeSet<_>>();
        // A command and a disappearing alias alone are insufficient. Require
        // a new same-type friendly at the old site with no competing match.
        let mut proposals = BTreeMap::<Host, Vec<(bool, Host, i32)>>::new();
        for old in self.candidates.drain(..) {
            if !old.holder.find(t).is_some_and(|c| operational(t, c)) {
                continue;
            }
            let radius = if old.site { 0 } else { 9 };
            let mut candidates =
                t.w.units
                    .iter()
                    .chain(&t.w.bases)
                    .filter(|u| u.code == old.kind && u.pos.d(old.at) <= radius)
                    .filter_map(|&u| {
                        let h = Host::owned(t, u);
                        if old.site != matches!(h, Host::Site(_))
                            || self.before.contains_key(&h)
                            || missing
                                .iter()
                                .any(|(p, k)| u.code == **k && u.pos.d(*p) <= radius)
                        {
                            return None;
                        }
                        Some((u, h))
                    });
            let Some((u, subject)) = candidates.next() else {
                continue;
            };
            // A surviving contact that is at least as close as our presumed
            // transfer explains the previous observation just as well.
            if candidates.next().is_some()
                || t.intel.targets.iter().any(|e| {
                    e.enemy && e.object.code == old.kind && e.center().d(old.at) <= u.pos.d(old.at)
                })
            {
                continue;
            }
            if claimed.contains(&subject) {
                continue;
            }
            let s = t.book.profile(u);
            proposals.entry(subject).or_default().push((
                old.issued,
                old.holder,
                price(s) * u.hp.unwrap_or(100) / 100,
            ));
        }
        for (subject, mut group) in proposals {
            if group.iter().any(|v| v.0) {
                group.retain(|v| v.0);
            }
            if group.len() != 1 || self.bonds.len() >= 64 {
                continue;
            }
            let (issued, holder, estimate) = group[0];
            if holder == subject || !claimed.insert(subject) {
                continue;
            }
            if holder.find(t).is_some_and(|c| {
                let s = t.book.profile(c);
                capacity(s) == 1 && !s.primary.infinite
            }) {
                self.bonds.retain(|b| b.holder != holder);
            }
            self.bonds.push(Bond {
                holder,
                subject,
                estimate,
            });
            if !issued {
                self.last.insert(holder, now);
            }
        }
        let mut result = Links::default();
        for &b in &self.bonds {
            let Some(u) = b.subject.find(t) else { continue };
            *result.held.entry(b.holder).or_default() += 1;
            result.value += b.estimate;
            result.bonds.push(b);
            match b.subject {
                Host::Unit(id) => {
                    result.reversible.insert(id);
                    result.reversible_cells.insert((u.pos, u.code.to_owned()));
                }
                Host::Site(p) => {
                    result.sites.insert(p);
                }
            }
        }
        result
    }

    pub fn submitted(&mut self, t: &Turn, orders: &[String]) {
        self.candidates.clear();
        self.before.clear();
        for u in
            t.w.units
                .iter()
                .chain(&t.w.bases)
                .copied()
                .filter(|&u| operational(t, u))
                .take(32)
        {
            let holder = Host::owned(t, u);
            let stat = t.book.profile(u);
            if let Host::Unit(id) = holder
                && let Some(p) = stat.psychic_pulse()
                && t.w
                    .actions(u)
                    .any(|a| a["kind"] == "deploy" && orders.iter().any(|x| x == text(a, "id")))
            {
                self.pulses.insert(
                    id,
                    t.w.frame
                        .saturating_add(stat.reload(&p).clamp(16, 512) as u32),
                );
                continue;
            }
            let issued =
                t.w.actions(u)
                    .find(|a| {
                        orders.iter().any(|x| x == text(a, "id"))
                            && matches!(text(a, "kind"), "attack" | "force_attack")
                    })
                    .map(|a| text(a, "target"));
            if issued.is_some() {
                self.last.insert(holder, t.w.frame);
            }
            for e in t
                .intel
                .targets
                .iter()
                .filter(|e| e.enemy && stat.can_control(&e.stats) && in_range(stat, u, **e))
                .take(16)
            {
                let manual = issued == Some(e.object.id);
                if self.candidates.len() >= 128 || !manual && !stat.passive {
                    continue;
                }
                self.candidates.push(Contact {
                    holder,
                    kind: e.object.code.to_owned(),
                    site: e.stats.building,
                    at: e.center(),
                    issued: manual,
                });
            }
        }
        if !self.candidates.is_empty() || !self.bonds.is_empty() {
            self.before =
                t.w.units
                    .iter()
                    .chain(&t.w.bases)
                    .take(512)
                    .map(|&u| (Host::owned(t, u), (u.pos, u.code.to_owned())))
                    .collect();
        }
    }

    pub fn plan<'a>(&self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        let links = &t.intel.knowledge.links;
        let mut reserved = BTreeSet::new();
        let mut cells = BTreeSet::new();
        for (&id, &u) in t.ids.units.iter().take(512) {
            if tasks.occupied.contains(&id) {
                continue;
            }
            let s = t.book.profile(u);
            if s.primary.effect != Effect::Control || s.control_slots == 0 || s.building {
                continue;
            }
            let host = Host::Unit(id);
            let n = links.count(host);
            let pressure = tasks.paths.iter().any(|path| path.threatens(u.pos));
            let cooling = self.last.get(&host).is_some_and(|f| {
                t.w.frame.saturating_sub(*f) < s.primary.reload.clamp(16, 240) as u32
            });
            if !pressure
                && !self.pulses.contains_key(&id)
                && let Some(choice) = pulse::offer(
                    t,
                    u,
                    s,
                    &mut reserved,
                    n == 0 && !cooling && !links.reversible.contains(&id),
                    tasks,
                    &cells,
                )
            {
                tasks.occupied.insert(id);
                match choice {
                    pulse::Choice::Fire(deploy) => {
                        tasks.events.push("mind_pulse");
                        out.push((241, Intent::Offered(deploy)));
                    }
                    pulse::Choice::Step(p, intent) => {
                        tasks.events.push("mind_step");
                        cells.insert(p);
                        if let Some(i) = intent {
                            out.push((181, i));
                        }
                    }
                }
                continue;
            }
            let mut targets = vec![];
            // Infinite capture can overload automatically while moving.
            // Count even cheap, otherwise harmless decoys near the safe limit.
            // New friendlies of unclear origin might already occupy
            // slots. Do not assign bonds or economic credit for them.
            let uncertain = s.primary.infinite
                && self.before.contains_key(&host)
                && t.ids.units.iter().take(512).any(|(&key, &o)| {
                    !self.before.contains_key(&Host::Unit(key))
                        && !links.reversible.contains(&key)
                        && point(o.pos).distance(point(u.pos)) <= s.primary.range + 2 * SCALE
                        && s.can_control(&t.book.profile(o))
                });
            let saturating = s.primary.infinite
                && n > 0
                && t.intel
                    .targets
                    .iter()
                    .filter(|e| {
                        e.enemy
                            && s.can_control(&e.stats)
                            && crate::calibration::distance(u, **e) <= s.primary.range + SCALE
                    })
                    .take(capacity(s) + 1)
                    .count()
                    + n
                    > capacity(s);
            let follow = saturating && !pressure && !cooling && self.follow_window(t, u, s, host);
            if n < capacity(s) && !cooling && !pressure && !uncertain && (!saturating || follow) {
                for action in
                    t.w.actions(u)
                        .filter(|o| matches!(text(o, "kind"), "attack" | "force_attack"))
                {
                    let Some(e) = t.intel.by_id(text(action, "target")) else {
                        continue;
                    };
                    if !e.enemy
                        || !s.can_control(&e.stats)
                        || !in_range(s, u, e)
                        || reserved.contains(e.object.id)
                        || follow && !self.screened_response(t, u, s, e)
                    {
                        continue;
                    }
                    let r = e.stats.hit(&s);
                    let value = worth(e.stats, e.object.hp.unwrap_or(100).max(10));
                    let score = value
                        + e.danger.min(1000)
                        + i32::from(r.damage > 0) * 250
                        + i32::from(e.stats.building) * 600
                        - e.center().d(u.pos);
                    if n == 0 || score >= 350 {
                        targets.push((std::cmp::Reverse(score), e.object.id));
                    }
                }
            }
            targets.sort_unstable();
            if let Some(&(_, target)) = targets.first() {
                reserved.insert(target);
                tasks.psychic.insert(id, target.to_owned());
                tasks.events.push("mind_opportunity");
                if follow {
                    tasks.events.push("mind_follow");
                }
                continue;
            }
            // No ordinary assault, attack-march, formation pursuit or
            // duplicate capture order may replace the retreat.
            let screened = t.ids.units.iter().take(512).any(|(&other, &o)| {
                other != id && crate::economy::TANK.contains(&o.code) && o.pos.d(u.pos) <= 12 * 12
            });
            if n < capacity(s)
                && !cooling
                && !pressure
                && !uncertain
                && !saturating
                && screened
                && let Some(target) = t
                    .intel
                    .targets
                    .iter()
                    .filter(|e| {
                        e.enemy
                            && !e.stats.building
                            && s.can_control(&e.stats)
                            && u.pos.d(e.center()) <= 24 * 24
                    })
                    .min_by_key(|e| u.pos.d(e.center()))
                    .map(|e| e.center())
                && let Some((p, i)) = position::approach(t, u, s, target, &cells)
            {
                tasks.occupied.insert(id);
                cells.insert(p);
                out.push((170, i));
                tasks.events.push("mind_approach");
                continue;
            }
            // A caster with a fighting screen and spare capacity joins the
            // ordinary muster/advance; combat resumes mind control on contact.
            if n == 0 && !cooling && !pressure && !uncertain && screened {
                tasks.events.push("mind_join");
                continue;
            }
            tasks.occupied.insert(id);
            if let Some((p, i)) = position::withdraw(t, u, s, host, n > 0 || cooling, tasks, &cells)
            {
                cells.insert(p);
                out.push((if pressure { 242 } else { 180 }, i));
                tasks.events.push(if pressure {
                    "mind_evade"
                } else if n > 0 {
                    "mind_preserve"
                } else {
                    "mind_screen"
                });
            } else {
                tasks.events.push("mind_hold");
            }
        }
    }
}
