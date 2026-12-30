//! Exact prefix reuse for one scene. The cache is deliberately local; only
//! semantic proposals can cross observations.
use super::{
    Stats,
    evidence::{CYCLES, Evidence, Reply},
    formation::Exchange,
    menu::{Codes, Path},
    simulation::{Events, Sim},
};

#[derive(Default)]
pub(super) struct Cache {
    rows: Vec<Option<Box<Line>>>,
}
struct Line {
    root: Codes,
    after_one: Sim,
    next: Codes,
    after_two: Sim,
}
impl Cache {
    /// The first modeled reply supplies a directed continuation. It has no
    /// privileged weight at scoring time.
    pub fn state(&self, p: Path, tick: usize) -> Option<&Sim> {
        let s = self.rows.first()?.as_ref()?;
        if s.root != p.root {
            return None;
        }
        match tick {
            1 => Some(&s.after_one),
            2 if s.next == p.next => Some(&s.after_two),
            _ => None,
        }
    }

    fn rollout(
        &mut self,
        e: &Evidence,
        r: usize,
        m: Reply,
        p: Path,
        stats: &mut Stats,
    ) -> (i64, Events, Exchange) {
        let mut state;
        if e.c.multistep {
            self.rows.resize_with(e.replies.len(), || None);
            let slot = &mut self.rows[r];
            let line = if let Some(line) = slot.as_mut().filter(|line| line.root == p.root) {
                stats.cache_hits += 1;
                if line.next == p.next {
                    stats.cache_hits += 1;
                } else {
                    line.next = p.next;
                    line.after_two.clone_from(&line.after_one);
                    line.after_two.orders(e, &p.next, Some(&p.root));
                    line.after_two.step(e, m, 1);
                }
                line
            } else {
                let mut one = Sim::new(e, m);
                one.orders(e, &p.root, None);
                one.step(e, m, 0);
                let mut two = one.clone();
                two.orders(e, &p.next, Some(&p.root));
                two.step(e, m, 1);
                let fresh = Line {
                    root: p.root,
                    after_one: one,
                    next: p.next,
                    after_two: two,
                };
                if let Some(prev) = slot {
                    **prev = fresh;
                    prev
                } else {
                    slot.insert(Box::new(fresh))
                }
            };
            state = line.after_two.clone();
        } else {
            state = Sim::new(e, m);
            state.orders(e, &p.root, None);
            state.step(e, m, 0);
            state.step(e, m, 1);
        }
        state.orders(e, &p.later, Some(&p.next));
        for tick in 2..CYCLES {
            state.step(e, m, tick);
        }
        state.finish(e);
        (state.value(e), state.events, state.exchange)
    }

    /// A partially scored plan is rejected only when even the optimistic
    /// remaining weighted value cannot reach the exact incumbent.
    pub fn score(
        &mut self,
        e: &Evidence,
        p: Path,
        stats: &mut Stats,
        floor: Option<i64>,
    ) -> Option<Score> {
        let total = e.replies.iter().map(|x| x.1).sum::<i64>();
        let mut remaining = total;
        let mut sum = 0;
        let mut s = Score {
            worst: i64::MAX,
            events: Events {
                kites: usize::MAX,
                ..Events::default()
            },
            ..Score::default()
        };
        let blend = |worst: i64, mean: i64| {
            if e.c.adversarial {
                (mean + worst) / 2
            } else {
                worst
            }
        };
        for (r, &(m, weight)) in e.replies.iter().enumerate() {
            let (value, events, exchange) = self.rollout(e, r, m, p, stats);
            s.exchange[r] = exchange;
            debug_assert!(value <= e.upper);
            stats.branches += 1;
            s.worst = s.worst.min(value);
            sum += value * weight;
            remaining -= weight;
            if remaining > 0
                && floor.is_some_and(|v| blend(s.worst, (sum + e.upper * remaining) / total) < v)
            {
                return None;
            }
            s.events.merge(events);
        }
        s.mean = sum / total;
        s.value = blend(s.worst, s.mean);
        Some(s)
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Score {
    pub value: i64,
    pub mean: i64,
    pub worst: i64,
    pub events: Events,
    pub exchange: [Exchange; 4],
}

impl Events {
    /// Report a per-event peak over alternative worlds, never count two
    /// mutually exclusive hypotheses as two observed game events.
    fn merge(&mut self, other: Self) {
        self.kites = self.kites.min(other.kites);
        self.unsupported = self.unsupported.max(other.unsupported);
        self.clocks = self.clocks.max(other.clocks);
        self.delayed = self.delayed.max(other.delayed);
        self.incoming = self.incoming.max(other.incoming);
        self.controls = self.controls.max(other.controls);
        self.releases = self.releases.max(other.releases);
        self.effects = self.effects.max(other.effects);
        self.suppressions = self.suppressions.max(other.suppressions);
        self.suppressed_losses = self.suppressed_losses.max(other.suppressed_losses);
        self.fragments = self.fragments.max(other.fragments);
        self.quarry = self.quarry.max(other.quarry);
        self.regroups = self.regroups.max(other.regroups);
        self.reliefs = self.reliefs.max(other.reliefs);
        self.retreats = self.retreats.max(other.retreats);
    }
    pub fn record(&self, s: &mut Stats) {
        s.calibrated = self.clocks;
        s.unsupported_fire_cost = self.unsupported;
        s.delayed = self.delayed;
        s.incoming = self.incoming;
        s.controls = self.controls;
        s.releases = self.releases;
        s.effects = self.effects;
        s.suppressions = self.suppressions;
        s.suppressed_losses = self.suppressed_losses;
        s.fragments = self.fragments;
        s.quarry = self.quarry;
        s.regroups = self.regroups;
        s.reliefs = self.reliefs;
        s.retreats = self.retreats;
    }
}
