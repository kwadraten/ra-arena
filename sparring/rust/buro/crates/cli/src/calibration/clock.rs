//! Per-game, interval-censored stationary damage observations. A missing
//! observation is never a miss. No fitted constants are loaded from disk.
use super::*;

const CAP: usize = 64;
const HORIZON: i32 = DT as i32 * SAMPLES as i32;

/// Elapsed simulation frames to the next visible loss. These empirical
/// bounds include travel; they are neither cooldown nor a guaranteed hit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Estimate {
    pub earliest: i32,
    pub latest: i32,
    pub delay: Option<i32>,
    pub samples: u32,
    pub phase: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    rules: String,
    unit: String,
    target: String,
    rank: i32,
    size: (i32, i32),
    weapon: [i32; 8],
    range_band: i32,
    arc: bool,
    turret: bool,
    repair: bool,
}

impl Key {
    fn new(turn: &Turn, u: Object, t: Target, h: Hit) -> Option<Self> {
        let s = turn.book.profile(u);
        let p = s.primary;
        // The stock observation bucket can hide small hits. At most one
        // volley should fit into any 16-frame sampling gap.
        let width = (t.stats.full + 19) / 20;
        if !t.stats.building
            || h.damage < width
            || h.reload < 2 * DT as i32
            || p.damage(&t.stats) != h.damage
            || h.reload != p.reload
            || p.range != h.range
            || s.occupier
            || s.gunner
            || s.air
            || s.building
            || s.deployer
        {
            return None;
        }
        Some(Self {
            rules: turn.map.atlas.rules_hash.clone(),
            unit: u.code.to_owned(),
            target: t.object.code.to_owned(),
            rank: i32::from(s.veteran),
            size: t.stats.footprint,
            weapon: [
                h.damage,
                h.reload,
                h.range,
                h.min,
                p.base,
                t.stats.full,
                turn.book.repair_step,
                turn.book.repair_period,
            ],
            range_band: distance(u, t) / (2 * SCALE),
            arc: p.arcing && !p.inviso,
            turret: s.turret,
            repair: t.stats.click_repair,
        })
    }
}

pub(super) struct Trace {
    key: Key,
    origin: Cell,
    drops: Vec<u32>,
    valid: bool,
}

impl Trace {
    pub(super) fn begin(turn: &Turn, u: Object, t: Target, h: Hit) -> Option<Self> {
        Some(Self {
            key: Key::new(turn, u, t, h)?,
            origin: u.pos,
            drops: Vec::new(),
            valid: true,
        })
    }
    pub(super) fn observe(
        &mut self,
        turn: &Turn,
        u: Object,
        t: Target,
        h: Hit,
        elapsed: u32,
        (before, after): (i32, i32),
    ) {
        if !self.valid
            || u.pos != self.origin
            || Key::new(turn, u, t, h).as_ref() != Some(&self.key)
        {
            self.valid = false;
            return;
        }
        if before == after {
            return;
        }
        let Some((lo, hi)) = loss(t.stats.full, before, after) else {
            self.valid = false;
            return;
        };
        let repair = crate::production::repair_window(
            turn.book,
            t.stats,
            turn.w.frame.saturating_sub(DT),
            DT,
        )
        .0;
        if lo <= 0
            || !(lo..=hi).contains(&h.damage)
            || hi.saturating_add(repair) >= h.damage.saturating_mul(2)
        {
            self.valid = false;
            return;
        }
        self.drops.push(elapsed);
    }
}

#[derive(Default)]
struct Distribution {
    first: [u32; SAMPLES],
    censored: u32,
}
impl Distribution {
    fn estimate(&self) -> Estimate {
        let samples = self.first.iter().sum::<u32>();
        let low = self.first.iter().position(|v| *v > 0).unwrap_or(0) as i32 * DT as i32;
        let high = self
            .first
            .iter()
            .rposition(|v| *v > 0)
            .map_or(HORIZON, |j| (j + 1) as i32 * DT as i32);
        // Do not fit a point to a broad distribution or a censored tail.
        let accepted = samples >= 2 && self.censored == 0 && high - low <= 2 * DT as i32;
        let delay = accepted.then(|| {
            let mut n = 0;
            let mid = self
                .first
                .iter()
                .position(|v| {
                    n += *v;
                    n >= samples.div_ceil(2)
                })
                .unwrap_or_default();
            mid as i32 * DT as i32 + DT as i32 / 2
        });
        Estimate {
            earliest: if accepted { low } else { 0 },
            latest: if accepted { high } else { HORIZON },
            delay,
            samples,
            phase: false,
        }
    }
}

struct Phase {
    key: Key,
    owner: String,
    cell: Cell,
    origin: Cell,
    age: i32,
}

#[derive(Default)]
pub(super) struct Timing {
    bins: BTreeMap<Key, Distribution>,
    recent: BTreeMap<Actor, Phase>,
    completed: u64,
    rejected: u64,
    pub(super) forecasts: Vec<Value>,
}
impl Timing {
    pub(super) fn advance(&mut self) {
        self.recent.clear();
        self.forecasts.clear();
    }
    pub(super) fn record(&mut self, p: &Trial) {
        let Some(tr) = &p.trace else {
            return;
        };
        if !tr.valid || (self.bins.len() >= CAP && !self.bins.contains_key(&tr.key)) {
            self.rejected += 1;
            return;
        }
        self.completed += 1;
        let bin = self.bins.entry(tr.key.clone()).or_default();
        let [at] = tr.drops.as_slice() else {
            if tr.drops.is_empty() && p.pct == 100 {
                bin.censored += 1;
            }
            return;
        };
        if p.pct == 100 {
            bin.first[(at / DT - 1) as usize] += 1;
        }
        self.recent.insert(
            p.actor,
            Phase {
                key: tr.key.clone(),
                owner: p.owner.clone(),
                cell: p.cell,
                origin: tr.origin,
                age: HORIZON - *at as i32,
            },
        );
    }
    pub(super) fn diagnostics(&self) -> Value {
        json!({"completed":self.completed,"rejected":self.rejected,"bins":self.bins.len(),
        "ready":self.bins.values().filter(|b|b.estimate().delay.is_some()).count(),
        "phase":self.recent.len(),"predictions":self.forecasts})
    }
}

impl Calibration {
    pub(crate) fn estimate(
        &self,
        turn: &Turn,
        actor: Actor,
        target: Target,
    ) -> Option<super::Estimate> {
        if self.timing.bins.is_empty()
            || self.last != Some(turn.w.frame)
            || !target.enemy
            || !target.stats.building
        {
            return None;
        }
        let u = turn.ids.get(actor)?;
        let hit = eligible(turn.book.profile(u), target.stats)?;
        let key = Key::new(turn, u, target, hit)?;
        let phase = self.timing.recent.get(&actor).filter(|p| {
            p.key == key
                && p.cell == target.center()
                && p.origin == u.pos
                && text(target.object.raw, "owner") == p.owner
        });
        if phase.is_none()
            && (target.object.hp != Some(100) || !self.timing.bins.contains_key(&key))
        {
            return None;
        }
        Trial::begin(turn, u, target).ok()?;
        let estimate = self.timing.bins.get(&key)?.estimate();
        if let Some(p) = phase {
            let latest = hit.reload - p.age;
            if latest < DT as i32 {
                return None;
            }
            return Some(Estimate {
                earliest: latest - DT as i32,
                latest,
                delay: Some(latest - DT as i32 / 2),
                samples: 1,
                phase: true,
            });
        }
        Some(estimate)
    }
}
