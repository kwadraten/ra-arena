//! Exact prefix reuse for one scene. The cache is deliberately local; only
//! semantic proposals can cross observations.
use super::{
    Stats,
    evidence::{CYCLES, Evidence, Reply},
    formation::Exchange,
    menu::{Codes, Path},
    simulation::{Approaches, Events, Sim},
};

#[derive(Default)]
pub(super) struct Cache {
    rows: Vec<Row>,
    approaches: Approaches,
}
#[derive(Default)]
struct Row {
    // Early pruning can visit one reply but skip its equivalent partner.
    // Each counts its own prefix hits. Only distinct rollouts store states.
    prefix: Option<(Codes, Codes)>,
    line: Option<Box<Line>>,
}
struct Line {
    after_one: Sim,
    after_two: Sim,
}
impl Cache {
    /// The first modeled reply supplies a directed continuation. It has no
    /// privileged weight at scoring time.
    pub fn state(&self, p: Path, tick: usize) -> Option<&Sim> {
        let row = self.rows.first()?;
        let (root, next) = row.prefix?;
        let s = row.line.as_ref()?;
        if root != p.root {
            return None;
        }
        match tick {
            1 => Some(&s.after_one),
            2 if next == p.next => Some(&s.after_two),
            _ => None,
        }
    }

    fn rollout(
        &mut self,
        e: &Evidence,
        r: usize,
        m: Reply,
        p: Path,
        hits: usize,
    ) -> (i64, Events, Exchange) {
        let mut state;
        if e.c.multistep {
            let slot = &mut self.rows[r].line;
            let line = if let Some(line) = slot.as_mut().filter(|_| hits > 0) {
                if hits == 1 {
                    line.after_two.clone_from(&line.after_one);
                    line.after_two.orders(e, &p.next, Some(&p.root));
                    line.after_two.step_with(e, m, 1, &mut self.approaches);
                }
                line
            } else {
                let mut one = Sim::new(e, m);
                one.orders(e, &p.root, None);
                one.step_with(e, m, 0, &mut self.approaches);
                let mut two = one.clone();
                two.orders(e, &p.next, Some(&p.root));
                two.step_with(e, m, 1, &mut self.approaches);
                let fresh = Line {
                    after_one: one,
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
            state.step_with(e, m, 0, &mut self.approaches);
            state.step_with(e, m, 1, &mut self.approaches);
        }
        state.orders(e, &p.later, Some(&p.next));
        for tick in 2..CYCLES {
            state.step_with(e, m, tick, &mut self.approaches);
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
        if e.c.multistep {
            self.rows.resize_with(e.replies.len(), Row::default);
        }
        let mut first = [(0, Events::default()); 2];
        for (r, &(m, weight)) in e.replies.iter().enumerate() {
            let mut hits = 0;
            if e.c.multistep
                && let Some((root, next)) = self.rows[r].prefix.replace((p.root, p.next))
                && root == p.root
            {
                hits = 1 + usize::from(next == p.next);
                stats.cache_hits += hits;
            }
            // Keep the mixture, pruning and branch budget in their original
            // order. Hold repeats Nearest, Kite repeats Focus for this path.
            let (value, events) = if e.fixed_pairs && r >= 2 {
                s.exchange[r] = s.exchange[r - 2];
                first[r - 2]
            } else {
                let (value, events, exchange) = self.rollout(e, r, m, p, hits);
                s.exchange[r] = exchange;
                if e.fixed_pairs {
                    first[r] = (value, events);
                }
                (value, events)
            };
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

#[cfg(test)]
#[test]
fn a_partial_cut_tracks_each_logical_prefix_but_saves_only_two_simulations() {
    use super::{
        Cadence, Context,
        tests::{battle, weapon},
    };
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 100).no_auto = true;
    let c = Context {
        cadence: vec![Cadence::Ordered {
            actor: 0,
            ready: 128,
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut cache = Cache::default();
    let mut stats = Stats::default();
    let attack = Path::constant([0; crate::MAX_FRIENDS]);
    let mut guard = attack.root;
    guard[0] = 1;
    let first = cache.score(&e, attack, &mut stats, None).unwrap();
    assert!(first.worst < first.mean);
    assert_eq!(cache.rows.iter().filter(|r| r.line.is_some()).count(), 2);
    assert!(
        cache
            .score(&e, Path::constant(guard), &mut stats, Some(i64::MAX))
            .is_none()
    );
    let again = cache.score(&e, attack, &mut stats, None).unwrap();
    assert_eq!(first.value, again.value);
    // Only Nearest saw Guard, the other three still have both attack steps.
    assert_eq!((stats.branches, stats.cache_hits), (9, 6));
}
