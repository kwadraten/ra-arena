//! Account for infantry appearances before interpreting motion towards our sites.
//! A missing explanation only requests observation. It can never change a unit's
//! owner, target permissions, detector state or eligibility for friendly fire.
use crate::{combat::Turn, memory::Knowledge, rules::Kind, strategic::price, world::*};
use ares_search::SCALE;
use ares_tasks::Actor;
use std::collections::BTreeMap;
mod descent;
pub use descent::{Descent, DropStatus};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Origin {
    Initial,
    Production,
    Shelter,
    Convoy,
    Landing,
    Formation,
    Transfer,
    ForeignExit,
    Unexplained,
}
#[derive(Clone, Copy)]
struct History {
    from: Cell,
    since: u32,
    samples: u16,
    source: Origin,
}
#[derive(Default)]
pub struct Census {
    troops: BTreeMap<Actor, History>,
    transports: Vec<Cell>,
    previous: Vec<Cell>,
    buildings: Vec<Cell>,
    last: Option<u32>,
}
#[derive(Clone, Copy, Debug)]
pub struct Warning {
    pub site: Cell,
    pub approach: Cell,
    pub score: i32,
    reason: &'static str,
}
#[derive(Default)]
pub struct Report {
    pub alert: Option<Warning>,
    pub scout: Option<Cell>,
    pub unaccounted: usize,
    pub from_exit: usize,
    pub confirmed: usize,
    pub arrivals: usize,
}
impl Report {
    pub fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"unexplained":self.unaccounted,"foreignExit":self.from_exit,"knownOrigin":self.confirmed,
            "fresh":self.arrivals,"scout":self.scout.map(|p|[p.0,p.1]),"alert":self.alert.map(|v|(v.reason,v.site.0,v.site.1,v.approach.0,v.approach.1,v.score))})
    }
    fn warn(&mut self, w: Warning) {
        if self
            .alert
            .is_none_or(|a| (a.score, a.site) < (w.score, w.site))
        {
            self.alert = Some(w);
        }
    }
}

fn exits<'a>(t: &'a Turn) -> impl Iterator<Item = Cell> + 'a {
    t.intel
        .knowledge
        .contacts
        .iter()
        .filter(|c| {
            c.fixed
                && c.quality >= 60
                && (t.book.kind(&c.code) == Kind::Barracks
                    || t.book.get(&c.code, &c.category, 0, None).factory == "infantry")
        })
        .map(|c| c.cell)
}

impl Census {
    fn explain(
        &self,
        t: &Turn,
        u: Object,
        initial: bool,
        landing: Option<(Cell, u32, u32, &'static str)>,
    ) -> Origin {
        let p = u.pos;
        if initial {
            return Origin::Initial;
        }
        if landing.is_some_and(|(q, lo, hi, code)| {
            code == u.code && (lo..=hi).contains(&t.w.frame) && q.d(p) <= 64
        }) {
            return Origin::Landing;
        }
        if self.transports.iter().any(|q| q.d(p) <= 25)
            || t.w.units.iter().any(|&q| {
                q.code != crate::knowledge::PARADROP_CODE
                    && q.pos.d(p) <= 16
                    && t.book.profile(q).seats > 0
            })
        {
            return Origin::Convoy;
        }
        if t.w.bases.iter().any(|&q| {
            q.pos.d(p) <= 49
                && (t.book.profile(q).factory == "infantry"
                    || t.book.kind(q.code) == Kind::Barracks)
        }) {
            return Origin::Production;
        }
        // Sold buildings, garrisons, hospital exits and local reinforcements
        // can all create actors without an unambiguous predecessor.
        if self.buildings.iter().any(|q| q.d(p) <= 36) || t.w.bases.iter().any(|q| q.pos.d(p) <= 36)
        {
            return Origin::Shelter;
        }
        if self.previous.iter().any(|q| q.d(p) <= 49) {
            return Origin::Transfer;
        }
        if exits(t).any(|q| p.d(q) <= 36) {
            Origin::ForeignExit
        } else {
            Origin::Unexplained
        }
    }

    pub fn observe(
        &mut self,
        t: &Turn,
        landing: Option<(Cell, u32, u32, &'static str)>,
        in_formation: impl Fn(Actor) -> bool,
    ) -> Report {
        let w = t.w;
        let mut report = Report::default();
        if !t.policy.knobs.on("security")
            || !t.policy.knobs.on("provenance")
            || !t.policy.knobs.on("memory")
        {
            *self = Self::default();
            return report;
        }
        let initial = self.last.is_none_or(|n| w.frame <= n || w.frame - n > 64);
        if initial {
            self.troops.clear();
        }
        self.last = Some(w.frame);
        self.troops.retain(|&id, _| t.ids.get(id).is_some());
        let mut sites = w
            .bases
            .iter()
            .copied()
            .filter(|&u| t.book.profile(u).spyable)
            .take(128)
            .collect::<Vec<_>>();
        sites.sort_by_key(|b| b.pos);
        for (&actor, &u) in t
            .ids
            .units
            .iter()
            .filter(|(_, u)| u.category == "infantry")
            .take(512)
        {
            let mut history = self.troops.get(&actor).copied().unwrap_or_else(|| {
                report.arrivals += 1;
                History {
                    from: u.pos,
                    since: w.frame,
                    samples: 0,
                    source: self.explain(t, u, initial, landing),
                }
            });
            history.samples = history.samples.saturating_add(1);
            let assigned = in_formation(actor);
            if assigned && history.source == Origin::Unexplained {
                history.source = Origin::Formation;
            }
            if !matches!(history.source, Origin::Initial | Origin::Landing)
                && landing.is_some_and(|(p, lo, hi, code)| {
                    code == u.code
                        && history.since >= lo
                        && history.since <= hi
                        && p.d(history.from) <= 64
                })
            {
                history.source = Origin::Landing;
            }
            self.troops.insert(actor, history);
            let foreign = history.source == Origin::ForeignExit;
            if !foreign && history.source != Origin::Unexplained {
                report.confirmed += 1;
                continue;
            }
            report.unaccounted += 1;
            report.from_exit += usize::from(foreign);
            // An appearance alone could be a crate, rescued unit or returned
            // transport. Require a sustained approach and an exposed entrance.
            if history.samples < 3
                || w.frame.saturating_sub(history.since) > 1500
                || u.pos.d(history.from) < 9
                || (!foreign && assigned)
            {
                continue;
            }
            let Some((prior, ..)) = t.ids.previous.get(&actor) else {
                continue;
            };
            for b in &sites {
                let d = b.pos.d(u.pos);
                if d > 196 || prior.d(b.pos) < d || history.from.d(b.pos) <= d + 32 {
                    continue;
                }
                if !foreign && history.samples < 5 {
                    continue;
                }
                report.warn(Warning {
                    site: b.pos,
                    approach: u.pos,
                    score: if foreign { 1500 } else { 700 },
                    reason: if foreign {
                        "foreign_exit"
                    } else {
                        "unexplained_approach"
                    },
                });
            }
        }
        self.previous = w.units.iter().take(512).map(|u| u.pos).collect();
        self.buildings = w.bases.iter().take(256).map(|u| u.pos).collect();
        self.transports = w
            .units
            .iter()
            .filter(|&&u| u.code != crate::knowledge::PARADROP_CODE && t.book.profile(u).seats > 0)
            .take(64)
            .map(|u| u.pos)
            .collect();
        ingress(t, &sites, &mut report, &t.intel.knowledge);
        report
    }
}

/// Extrapolate only a likely approach. Never put a synthetic unit into Intel.
fn ingress(t: &Turn, sites: &[Object], out: &mut Report, k: &Knowledge) {
    let w = t.w;
    let Some(&first) = sites.first() else { return };
    let exits = exits(t).take(24).collect::<Vec<_>>();
    let mut best = 0;
    for c in k
        .contacts
        .iter()
        .filter(|c| !c.fixed && c.category == "infantry")
        .take(192)
    {
        let age = w.frame.saturating_sub(c.seen);
        let s = t.book.get(&c.code, &c.category, 0, None);
        if !s.spy || age > 240 {
            continue;
        }
        let start = c.trail.origin.unwrap_or(c.cell);
        let source = exits.iter().any(|q| q.d(start) <= 49);
        let speed = s.speed.max(1);
        let reach = (speed * age as i32 / SCALE + 2).min(20);
        for &b in sites {
            let d = c.cell.d(b.pos).isqrt();
            let progress = start.d(b.pos).isqrt() - d;
            let closing = c.trail.samples >= 2
                && progress >= 1
                && c.trail.gap <= 32
                && c.previous.is_some_and(|p| p.d(b.pos) >= c.cell.d(b.pos));
            // A receding contact, or one that never moved and immediately
            // vanished, deserves at most a scouting request.
            let eta = ((d - reach - 1).max(0) * SCALE) / speed;
            if d > 18 && eta > 140 && (source || closing) {
                let p = Cell((c.cell.0 * 2 + b.pos.0) / 3, (c.cell.1 * 2 + b.pos.1) / 3);
                let key =
                    (i32::from(source) * 300 + progress.clamp(0, 10) * 15 + 1000 / (1 + d)).max(1);
                if key > best && !t.map.visible(p) && !k.avoid(first.pos, p) {
                    out.scout = Some(p);
                    best = key;
                }
            }
            if age == 0
                || eta > 176
                || d > reach + 15
                || (!closing && age > 48)
                || (!closing && d > 8)
            {
                continue;
            }
            let stats = t.book.profile(b);
            let asset = if t.book.kind(b.code) == Kind::Factory {
                2600
            } else if t.book.kind(b.code) == Kind::Refinery {
                1600 + w.cash.unwrap_or(0).clamp(0, 6000) / 3
            } else if stats.power > w.surplus.unwrap_or(0).max(0) {
                2000
            } else {
                price(stats).clamp(0, 2200)
            };
            let score = asset + i32::from(closing) * 1400 + i32::from(source) * 600 + 1800
                - eta * 6
                - age as i32 * 5;
            if score >= 1200 {
                out.warn(Warning {
                    site: b.pos,
                    approach: c.cell,
                    score,
                    reason: "lost_spy",
                });
            }
        }
    }
}
