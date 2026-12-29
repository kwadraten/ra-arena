//! Evidence of a failed commitment belongs to a specific position and
//! public owner. Do not infer casualties from changing temporary identities,
//! disappearing hostile icons, or a proposal that never reached execution.
use super::*;
mod gains;
mod line;
pub(super) use gains::Gains;
pub(super) use line::{Impact, Line};
const RECORDS: usize = 32;

#[derive(Default)]
pub(super) struct Record {
    sites: Vec<Site>,
    attempt: Option<Wave>,
    waves: u32,
    failures: u32,
    pub(super) event: Option<&'static str>,
}
struct Site {
    pos: Cell,
    owner: String,
    seen: u32,
    failures: usize,
    minimum: usize,
    pause: u32,
    withdraw: u32,
    opposition: i32,
    peak_at: u32,
}
struct Wave {
    pos: Cell,
    owner: String,
    start: u32,
    assigned: u32,
    moved: u32,
    arrival: i32,
    launched: usize,
    impact: Impact,
    line: Line,
    facilities: gains::Facilities,
    entered: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Focus<'a> {
    pos: Cell,
    owner: &'a str,
}
impl Focus<'_> {
    pub(super) fn matches(self, target: &Sighting) -> bool {
        self.pos.d(target.pos) < 324 && (self.owner.is_empty() || self.owner == target.owner)
    }
}
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Retry {
    pub failures: usize,
    pub minimum: usize,
    pub pause: bool,
    pub withdraw: bool,
    pub accepted: bool,
    pub launched: usize,
    pub entered: bool,
    pub impact: Impact,
    pub gains: Gains,
    pub waves: u32,
    pub wave_failures: u32,
}
impl Record {
    pub(super) fn cancel(&mut self) {
        self.attempt = None;
    }

    pub fn focus(&self) -> Option<Focus<'_>> {
        self.attempt.as_ref().map(|v| Focus {
            pos: v.pos,
            owner: &v.owner,
        })
    }
    fn locate(&mut self, p: Cell, owner: &str, now: u32) -> usize {
        if let Some(i) = self
            .sites
            .iter()
            .position(|s| s.owner == owner && p.d(s.pos) <= 324)
        {
            self.sites[i].seen = now;
            return i;
        }
        if self.sites.len() == RECORDS
            && let Some((i, _)) = self.sites.iter().enumerate().min_by_key(|(_, s)| s.seen)
        {
            self.sites.swap_remove(i);
        }
        self.sites.push(Site {
            pos: p,
            owner: owner.to_owned(),
            seen: now,
            failures: 0,
            minimum: 0,
            pause: 0,
            withdraw: 0,
            opposition: 0,
            peak_at: now,
        });
        self.sites.len() - 1
    }
    pub fn stabilize(&mut self, now: u32, e: &mut Enemy) {
        let Some(p) = e.goal.filter(|_| e.input.known) else {
            return;
        };
        let i = self.locate(p, &e.owner, now);
        let site = &mut self.sites[i];
        let observed = e.input.mobile + e.input.fixed;
        let clear = e.coverage >= 12 && e.recent;
        let delay = if clear { 64 } else { 480 };
        let fade = if clear { 192 } else { 960 };
        let after = now
            .saturating_sub(site.peak_at)
            .saturating_sub(delay)
            .min(fade);
        let floor = (i64::from(site.opposition) * i64::from(fade - after) / i64::from(fade)) as i32;
        if observed >= floor {
            site.opposition = observed;
            site.peak_at = now;
        }
        e.persistence = (floor - observed).max(0);
        // Previous defenders and a generic fog reserve may represent the
        // same units. Use the stronger prior without summing both.
        e.input.hidden = e.input.hidden.max(e.persistence);
    }
    pub fn reconcile(&mut self, t: &Turn, enemy: &Enemy, visible: bool) -> Retry {
        let now = t.w.frame;
        let mut impact = Impact::default();
        let mut gains = Gains::default();
        self.event = None;
        let Some(p) = enemy.goal else {
            self.attempt = None;
            return Retry {
                waves: self.waves,
                wave_failures: self.failures,
                ..Default::default()
            };
        };
        let i = self.locate(p, &enemy.owner, now);
        let site = &mut self.sites[i];
        if let Some(v) = &mut self.attempt {
            if v.owner != enemy.owner || v.pos.d(p) > 324 || visible && enemy.count == 0 {
                self.attempt = None;
                self.event = Some("retarget");
            } else {
                let preempted = now.saturating_sub(v.assigned) > if v.entered { 320 } else { 112 };
                let stalled = now.saturating_sub(v.moved) > 640;
                let exposed = v.entered && now.saturating_sub(v.start) >= 32;
                if v.entered {
                    gains = v.facilities.update(t, v.pos, &v.owner);
                    v.impact.checked = 0;
                    if now.saturating_sub(v.assigned) <= 160 {
                        v.line = std::mem::take(&mut v.line).close(t, v.pos, &mut v.impact);
                    }
                    impact = v.impact;
                }
                let loss_pct = t
                    .policy
                    .knobs
                    .get(crate::params::P::OperationsRepulseLossPct)
                    .clamp(25, 100);
                let repulsed =
                    exposed && impact.peak > 0 && impact.lost * 100 >= impact.peak * loss_pct;
                if repulsed && gains.major > 0 && gains.replacement >= impact.lost {
                    // Still stop at the same attrition threshold. Losing a
                    // damaged major producer changes the next siege. Recheck
                    // the remaining targets at the full gate, without charging
                    // another failed wave against the old base.
                    self.attempt = None;
                    self.event = Some("consolidate");
                    site.pause = now.saturating_add(96);
                    site.withdraw = site.pause;
                } else if repulsed {
                    self.failures = self.failures.saturating_add(1);
                    site.failures = (site.failures + 1).min(16);
                    site.minimum = site.minimum.max(v.launched).saturating_add(1).min(128);
                    site.pause = now.saturating_add(384);
                    site.withdraw = site.pause;
                    self.attempt = None;
                    self.event = Some("repulsed");
                } else if preempted {
                    self.attempt = None;
                    site.pause = now.saturating_add(96);
                    self.event = Some("preempted");
                } else if stalled && !v.entered || now.saturating_sub(v.start) > 2400 {
                    self.attempt = None;
                    site.pause = now.saturating_add(160);
                    self.event = Some("reroute");
                }
            }
        }
        Retry {
            failures: site.failures,
            minimum: site.minimum,
            pause: site.pause > now,
            withdraw: site.withdraw > now,
            accepted: self.attempt.is_some(),
            launched: self.attempt.as_ref().map_or(0, |v| v.launched),
            entered: self.attempt.as_ref().is_some_and(|v| v.entered),
            impact,
            gains,
            waves: self.waves,
            wave_failures: self.failures,
        }
    }
    pub fn assembling(&mut self, now: u32) {
        if let Some(v) = &mut self.attempt
            && !v.entered
        {
            // The campaign stays assigned while laggards move up. Only an
            // actual march changes arrival or extends the stall deadline.
            v.assigned = now;
        }
    }
    pub fn issued(
        &mut self,
        now: u32,
        d: &Directive,
        orders: usize,
        power: i32,
        distance: i32,
        line: Line,
    ) {
        if let Some(v) = &mut self.attempt {
            if power > 0 {
                v.assigned = now;
                if distance + 2 <= v.arrival {
                    v.moved = now;
                    v.arrival = distance;
                }
                v.entered |= distance <= 20 && d.enemy.recent;
                if v.entered {
                    v.impact.peak = v.impact.peak.max(power);
                    v.line = line;
                }
            }
            return;
        }
        if !d.allocation.now.assault || orders == 0 || power == 0 {
            return;
        }
        let Some(pos) = d.goal else {
            return;
        };
        self.waves = self.waves.saturating_add(1);
        self.attempt = Some(Wave {
            pos,
            owner: d.enemy.owner.clone(),
            start: now,
            assigned: now,
            moved: now,
            arrival: distance,
            launched: (power / d.unit_price().max(1)).max(1) as usize,
            impact: Impact {
                peak: power,
                ..Default::default()
            },
            line,
            facilities: Default::default(),
            entered: distance <= 20 && d.enemy.recent,
        });
    }
}
