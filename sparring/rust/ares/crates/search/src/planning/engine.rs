use std::collections::BTreeSet;

use super::{
    Budget, Decision, Forecast, Stats,
    evidence::{Evidence, STEP},
    formation::Exchange,
    memory,
    menu::{self, Book, Codes, Path},
    score::{Cache, Score},
    simulation::Sim,
};
use crate::Act;

#[derive(Clone, Copy)]
enum Stage {
    Seed,
    Group,
    Individual,
    Expanded,
    Joint,
    Rotation,
    March(usize),
    Continuation,
}

const WIDTH: usize = 5;
struct Engine<'a> {
    e: &'a Evidence<'a>,
    book: &'a Book,
    cache: Cache,
    seen: BTreeSet<Path>,
    beam: Vec<(i64, Path)>,
    best: Path,
    kites: usize,
    baseline: [Exchange; 4],
    outcome: [Exchange; 4],
    result: Decision,
    stats: Stats,
    limit: usize,
}
impl Engine<'_> {
    fn full(&self) -> bool {
        self.result.nodes >= self.limit
    }

    fn test(&mut self, p: Path, stage: Stage) {
        if self.full() {
            return;
        }
        if !self.seen.insert(p) {
            self.stats.duplicates += 1;
            return;
        }
        if self.result.score.is_some() && p.conflicts(self.e) {
            self.stats.conflicts += 1;
            return;
        }
        self.result.nodes += 1;
        match stage {
            Stage::Seed => self.result.seed_nodes += 1,
            Stage::Group => self.result.group_nodes += 1,
            Stage::Individual => self.result.individual_nodes += 1,
            Stage::Expanded
            | Stage::Continuation
            | Stage::Joint
            | Stage::March(_)
            | Stage::Rotation => self.result.expanded_nodes += 1,
        }
        self.stats.depth = self.stats.depth.max(p.depth());
        if let Stage::March(index) = stage {
            self.stats.march[index] += 1;
        }
        if matches!(stage, Stage::Joint | Stage::March(_) | Stage::Rotation) {
            self.stats.joint += 1;
        }
        if matches!(stage, Stage::Rotation) {
            self.stats.rotations += 1;
        }
        if p.depth() > 1 {
            self.stats.followups += 1;
        }
        // A losing constant plan can still have a strong continuation. Keep
        // the beam exact by pruning against its weakest member, not its best.
        let floor = if p.depth() > 1 || !self.e.c.multistep {
            self.result.score
        } else if self.beam.len() == WIDTH {
            self.beam.last().map(|x| x.0)
        } else {
            None
        };
        let Some(Score {
            value,
            mean,
            worst,
            events,
            exchange,
        }) = self.cache.score(self.e, p, &mut self.stats, floor)
        else {
            self.result.pruned += 1;
            return;
        };
        if p.depth() == 1 {
            let pos = self.beam.partition_point(|s| s.0 >= value);
            if pos < WIDTH {
                self.beam.insert(pos, (value, p));
                self.beam.truncate(WIDTH);
            }
        }
        if self.result.script_score.is_none() {
            self.result.script_score = Some(value);
            self.baseline = exchange;
        }
        if matches!(stage, Stage::Rotation) {
            self.stats.rotation_score = self.stats.rotation_score.max(Some(value));
        }
        // If exchanges are tied, prefer the already-realized moving shot
        // and immediate range advantage to relying on a later order.
        if self.result.score.is_none_or(|v| {
            value > v
                || value == v
                    && (events.kites > self.kites
                        || events.kites == self.kites && {
                            let held = if self.book.active != 0
                                && self.stats.mean == Some(mean)
                                && self.stats.worst == Some(worst)
                            {
                                self.book.retained(p).cmp(&self.book.retained(self.best))
                            } else {
                                std::cmp::Ordering::Equal
                            };
                            held.is_gt()
                                || held.is_eq()
                                    && self.e.c.shift
                                    && self.book.affinity(p) > self.book.affinity(self.best)
                        })
        }) {
            self.best = p;
            self.stats.winner = match stage {
                Stage::Seed => "seed",
                Stage::Group => "group",
                Stage::Individual => "individual",
                Stage::Expanded => "expanded",
                Stage::Joint => "joint",
                Stage::Rotation => "rotation",
                Stage::March(index) => ["advance", "spread", "wait"][index],
                Stage::Continuation => "continuation",
            };
            self.kites = events.kites;
            self.outcome = exchange;
            self.result.score = Some(value);
            self.stats.mean = Some(mean);
            self.stats.worst = Some(worst);
            events.record(&mut self.stats);
        }
    }

    fn root(&mut self, a: Codes, stage: Stage) {
        self.test(Path::constant(a), stage);
    }

    fn rotate(&mut self, future: bool) {
        let book = self.book;
        if book.pairs.is_empty() {
            return;
        }
        let attack = book.scripts[0];
        // A unit on the other shoulder may have a faster shot on a
        // different entry lane. Compare that allocation with focus fire,
        // while the actual pair still follows its agreed displacement.
        let mut close = attack;
        if future && self.e.n > self.e.b.friendly + 1 {
            for &i in &book.rank {
                let b = self.e.b;
                let a = b.actors[i];
                if let Some((_, k)) = book.choices[i]
                    .iter()
                    .filter_map(|&k| {
                        let Act::Pursue(j) = b.menus[i].legal[k as usize] else {
                            return None;
                        };
                        let h = b.hit(i, j);
                        let d = a.pos.distance(b.actors[j].pos);
                        if h.damage == 0
                            || h.suicide
                            || d < h.min
                            || self.e.ability(i, j).is_some()
                            || d > h.range && (a.speed == 0 || self.e.blocked[i] & (1 << j) != 0)
                        {
                            return None;
                        }
                        let speed = a.speed.max(1);
                        let entry = ((d - h.range).max(0) + speed - 1) / speed;
                        Some((
                            (entry.max(a.ready) + self.e.flight(i, j, d.min(h.range)), d),
                            k,
                        ))
                    })
                    .min()
                {
                    close[i] = k;
                }
            }
        }
        let mut both = attack;
        let mut used = 0;
        let anchor = self.best;
        // Try different geometries before spending another node on the
        // same two actors. Preserve other units' independently chosen shots.
        let alternatives = if future { 7 } else { 1 };
        for variant in 0..alternatives {
            for p in &book.pairs {
                if self.full() {
                    return;
                }
                let mut now = attack;
                p.apply(&mut now);
                if !future {
                    if p.members() & used == 0 {
                        used |= p.members();
                        p.apply(&mut both);
                    }
                    self.root(now, Stage::Rotation);
                    continue;
                }
                let mut cover = now;
                cover[p.reserve] = attack[p.reserve];
                let path = match variant {
                    0 => {
                        let mut plan = anchor;
                        p.apply(&mut plan.root);
                        plan.next[p.front] = p.fall_back;
                        plan.next[p.reserve] = attack[p.reserve];
                        plan.later[p.front] = attack[p.front];
                        plan.later[p.reserve] = attack[p.reserve];
                        plan
                    }
                    1 => Path {
                        root: now,
                        next: cover,
                        later: attack,
                    },
                    2 => {
                        let mut distributed = close;
                        distributed[p.front] = attack[p.front];
                        distributed[p.reserve] = attack[p.reserve];
                        if distributed == attack {
                            continue;
                        }
                        let mut open = distributed;
                        p.apply(&mut open);
                        let mut next = open;
                        next[p.reserve] = distributed[p.reserve];
                        Path {
                            root: open,
                            next,
                            later: distributed,
                        }
                    }
                    // Fire, then rotate if acquisition is delayed or an enemy
                    // has a longer reload. This is not a current handoff.
                    3 => Path {
                        root: attack,
                        next: now,
                        later: cover,
                    },
                    4 => Path {
                        root: now,
                        next: now,
                        later: attack,
                    },
                    _ => {
                        // If the relief becomes exposed, a third healthy
                        // member can make its withdrawal viable.
                        let others = self.e.squads[p.reserve] & !p.members() & !self.e.protected;
                        if others == 0 {
                            continue;
                        }
                        let Some(&k) = book.choices[p.reserve]
                            .iter()
                            .filter(|&&k| {
                                matches!(self.e.b.menus[p.reserve].legal[k as usize], Act::Move(_))
                            })
                            .max_by_key(|&&k| menu::movement(self.e, p.reserve, k))
                        else {
                            continue;
                        };
                        let mut relay = cover;
                        relay[p.reserve] = k;
                        if variant == 6 {
                            relay[p.front] = attack[p.front];
                        }
                        Path {
                            root: now,
                            next: cover,
                            later: relay,
                        }
                    }
                };
                self.test(path, Stage::Rotation);
            }
        }
        if !future {
            if used.count_ones() > 2 {
                self.root(both, Stage::Rotation);
            }
            // Compare the exchange with pulling the entire exposed squad
            // back. Other squads retain their original fire assignments.
            let mut withdraw = attack;
            let lead = book.pairs[0].front;
            let members = self.e.squads[lead] | (1u64 << lead);
            for &i in &book.rank {
                if members & (1u64 << i) == 0 {
                    continue;
                }
                if let Some(&k) = book.choices[i]
                    .iter()
                    .filter(|&&k| matches!(self.e.b.menus[i].legal[k as usize], Act::Move(_)))
                    .max_by_key(|&&k| menu::movement(self.e, i, k))
                {
                    withdraw[i] = k;
                }
            }
            self.root(withdraw, Stage::Joint);
        }
    }
    fn handoffs(&mut self) -> Vec<(usize, usize)> {
        let mut used = 0;
        let mut pairs = Vec::new();
        for prefer_confirmed in [true, false] {
            for &p in &self.book.pairs {
                if used & p.members() != 0
                    || !p.matches(&self.best.root)
                    || !self
                        .outcome
                        .iter()
                        .any(|o| o.engaged & p.members() == p.members())
                {
                    continue;
                }
                let confirmed = self
                    .outcome
                    .iter()
                    .zip(&self.baseline)
                    .any(|(o, b)| o.relieved(p, *b));
                if confirmed != prefer_confirmed {
                    continue;
                }
                used |= p.members();
                pairs.push((p.front, p.reserve));
                self.stats.screened += usize::from(confirmed);
            }
        }
        self.stats.rotated = pairs.len();
        pairs
    }

    fn seeds(&mut self) {
        let book = self.book;
        let mut first = book.scripts[0];
        if Path::constant(first).conflicts(self.e) {
            self.stats.conflicts += 1;
            if let Some(admitted) = book.seed(self.e) {
                self.stats.rerouted = admitted
                    .iter()
                    .zip(first)
                    .filter(|(x, y)| **x != *y)
                    .count();
                first = admitted;
            } else {
                // The caller did not authorize any collision-free set of
                // actions. Preserve its original script and report the gap.
                self.stats.forced_overlap = true;
            }
        }
        self.root(first, Stage::Seed);
        if book.rebound > 0 && !self.full() {
            self.stats.reused = book.rebound.count_ones() as usize;
            self.stats.continued = book.continued.count_ones() as usize;
            self.test(book.warm, Stage::Seed);
            if book.continued != 0 {
                self.root(book.warm.root, Stage::Seed);
            }
        }
        if self.stats.cap < 18 {
            self.rotate(false);
        }
        if self.e.c.joint && book.rank.len() > 1 {
            let setup = Sim::new(self.e, self.e.replies[0].0);
            for reverse in [false, true] {
                if self.full() {
                    return;
                }
                let assigned = setup.assign(self.e, book, self.best.root, 0, reverse);
                self.root(assigned, Stage::Joint);
            }
        }
        for v in book.scripts.into_iter().skip(1) {
            self.root(v, Stage::Seed);
        }
    }

    fn scripts(&mut self, grouped: bool) {
        let mut groups = Vec::new();
        let book = self.book;
        let actors = &self.e.b.actors;
        for &i in &book.rank {
            if self.full() {
                return;
            }
            let group = actors[i].group;
            if grouped && groups.contains(&group) {
                continue;
            }
            groups.push(group);
            let mut candidate = self.best.root;
            for script in book.scripts {
                if self.full() {
                    return;
                }
                if grouped {
                    for &j in &book.rank {
                        if actors[j].group == group {
                            candidate[j] = script[j];
                        }
                    }
                } else {
                    candidate[i] = script[i];
                }
                self.root(
                    candidate,
                    if grouped {
                        Stage::Group
                    } else {
                        Stage::Individual
                    },
                );
            }
        }
    }

    fn expand(&mut self) {
        let book = self.book;
        // Interleave critical actors instead of exhausting a single broad menu.
        let max = book
            .free
            .iter()
            .map(|&i| book.choices[i].len())
            .max()
            .unwrap_or(0);
        for idx in 0..max {
            for &i in &book.free {
                if self.full() {
                    return;
                }
                let Some(&k) = book.choices[i].get(idx) else {
                    continue;
                };
                if book.scripts.iter().any(|s| s[i] == k) {
                    continue;
                }
                let mut candidate = self.best.root;
                candidate[i] = k;
                self.root(candidate, Stage::Expanded);
            }
        }
    }

    fn pairs(&mut self) {
        let book = self.book;
        if !self.e.c.joint {
            return;
        }
        // A simultaneous target exchange may be neutral or worse for each
        // individual substitution while profitable for both together.
        for (idx, &i) in book.rank.iter().enumerate() {
            for &j in &book.rank[idx + 1..] {
                if self.full() {
                    return;
                }
                let mut pair = self.best.root;
                let a = &self.e.b.menus[i].legal;
                let b = &self.e.b.menus[j].legal;
                let (p, q) = (a[pair[i] as usize], b[pair[j] as usize]);
                if p == q {
                    continue;
                }
                let find = |index: usize, act| {
                    book.choices[index]
                        .iter()
                        .copied()
                        .find(|&k| self.e.b.menus[index].legal[k as usize] == act)
                };
                if let (Some(u), Some(v)) = (find(i, q), find(j, p)) {
                    pair[i] = u;
                    pair[j] = v;
                    self.root(pair, Stage::Joint);
                }
            }
        }
        for (idx, &i) in book.free.iter().enumerate() {
            for &j in &book.free[idx + 1..] {
                let base = self.best.root;
                for &ki in book.choices[i].iter().take(5) {
                    for &kj in book.choices[j].iter().take(5) {
                        if self.full() {
                            return;
                        }
                        if ki == base[i] || kj == base[j] {
                            continue;
                        }
                        let mut pair = base;
                        pair[i] = ki;
                        pair[j] = kj;
                        self.root(pair, Stage::Joint);
                    }
                }
            }
        }
    }

    fn break_contact(&self, root: Codes) -> Codes {
        let mut next = root;
        for &i in &self.book.rank {
            if matches!(
                self.e.b.menus[i].legal[root[i] as usize],
                Act::Move(_) | Act::Guard
            ) {
                next[i] = self.book.scripts[0][i];
            } else if let Some(&k) = self.book.choices[i]
                .iter()
                .max_by_key(|&&k| menu::movement(self.e, i, k))
                && menu::movement(self.e, i, k) > i64::MIN
            {
                next[i] = k;
            }
            if !self.e.c.joint && next[i] != root[i] {
                break;
            }
        }
        next
    }

    fn guide(&mut self, p: Path) {
        if self.full() {
            return;
        }
        let mut q = p;
        q.next = self.break_contact(q.root);
        q.later = q.root;
        if q.next == q.root {
            for &i in &self.book.rank {
                if let Some(&k) = self.book.choices[i].iter().find(|&&k| k != q.root[i]) {
                    q.next[i] = k;
                    break;
                }
            }
        }
        self.test(q, Stage::Continuation);
        if self.full() || !self.e.c.joint {
            return;
        }
        if let Some(one) = self.cache.state(q, 1) {
            let next = one.assign(self.e, self.book, q.root, STEP, false);
            let r = Path {
                root: q.root,
                next,
                later: next,
            };
            self.test(r, Stage::Continuation);
            q = r;
        }
        if self.full() {
            return;
        }
        if let Some(two) = self.cache.state(q, 2) {
            let later = two.assign(self.e, self.book, q.next, 2 * STEP, false);
            self.test(Path { later, ..q }, Stage::Continuation);
        }
    }

    fn deepen(&mut self) {
        let book = self.book;
        let roots = self.beam.clone();
        for &(_, p) in &roots {
            if self.full() {
                return;
            }
            self.guide(p);
        }
        // Actor-specific refinements include both a sustained order change
        // and a one-interval detour before the next attack.
        for &(_, p) in &roots {
            if self.full() {
                return;
            }
            for &i in &book.rank {
                for &k in &book.choices[i] {
                    if self.full() {
                        return;
                    }
                    let base = if p.root == self.best.root {
                        self.best
                    } else {
                        p
                    };
                    let mut q = base;
                    q.next[i] = k;
                    self.test(q, Stage::Continuation);
                    q.later[i] = k;
                    self.test(q, Stage::Continuation);
                    q.next[i] = base.next[i];
                    self.test(q, Stage::Continuation);
                }
            }
        }
    }
}

pub(super) fn run(e: &Evidence, cfg: Budget) -> Result<Forecast, &'static str> {
    let cap = menu::cap(e, cfg.nodes);
    let book = Book::new(e, cfg.free.min(cap))?;
    let mut engine = Engine {
        e,
        book: &book,
        cache: Cache::default(),
        seen: BTreeSet::new(),
        beam: Vec::new(),
        best: Path::constant(book.scripts[0]),
        kites: 0,
        baseline: [Exchange::default(); 4],
        outcome: [Exchange::default(); 4],
        result: Decision {
            free: book.free.clone(),
            ..Decision::default()
        },
        stats: Stats {
            cap,
            ..Stats::default()
        },
        limit: cap,
    };
    let reserve = if e.c.multistep {
        (cap * 2 / 5).min(cap - 1)
    } else {
        0
    };
    let first = cap - reserve;
    engine.limit = first;
    engine.seeds();
    let joint = super::cohesion::proposals(e, &book);
    for root in joint.iter().flatten() {
        engine.root(*root, Stage::Joint);
    }
    engine.limit = (first / 3).max(engine.result.nodes);
    engine.scripts(true);
    engine.limit = (first / 2).max(engine.result.nodes);
    engine.scripts(false);
    // Keep the primary portfolio in the same order under ablation. With a
    // broad budget, introduce dedicated exchanges after the ordinary beam.
    // Tiny budgets need an early candidate or they would never try a pair.
    let final_slots = if cap < 18 || book.pairs.is_empty() {
        0
    } else if e.c.multistep {
        (cap / 6).min(5 * book.pairs.len() + 2)
    } else {
        (cap / 6).min(book.pairs.len() + 2)
    };
    let march = super::cohesion::march(e, &book);
    let slots = march.iter().flatten().count().min(cap / 6);
    engine.limit = if e.c.multistep {
        first
    } else {
        first - final_slots - slots
    };
    engine.expand();
    engine.pairs();
    engine.scripts(false);
    // Keep the ordinary seeds, free actors and relief pass intact. Budget
    // joint advances against the tail of the speculative continuation pass.
    engine.limit = (cap - final_slots).saturating_sub(slots);
    if e.c.multistep {
        engine.deepen();
    }
    engine.limit = cap - slots;
    if final_slots > 0 {
        engine.rotate(false);
        if e.c.multistep {
            engine.rotate(true);
        }
    }
    // Spend unused continuation budget on a fresh improvement pass.
    if !engine.full() {
        engine.expand();
        engine.scripts(true);
        engine.scripts(false);
        engine.pairs();
    }
    // Evaluate fixed joint roots last so a subsequent local search cannot
    // split the formation or copy a non-free step into a different script.
    engine.limit = cap;
    let before_march = engine.best;
    // Movement lasts one decision, then resume the original fire script.
    // Only the current orders are submitted. No permanent pause on re-entry.
    if !engine.full() {
        let attack = book.scripts[0];
        for (index, root) in march.into_iter().enumerate() {
            if let Some(root) = root {
                let next = if e.c.multistep { attack } else { root };
                engine.test(
                    Path {
                        root,
                        next,
                        later: next,
                    },
                    Stage::March(index),
                );
            }
        }
    }
    let p = engine.best;
    for (stat, root) in engine.stats.cohesion.iter_mut().zip(joint) {
        if let Some(root) = root {
            for (i, &code) in root.iter().enumerate().take(e.b.menus.len()) {
                if code != book.scripts[0][i] {
                    stat[0] += 1;
                    stat[1] += usize::from(code == p.root[i]);
                }
            }
        }
    }
    engine.stats.sustained_eligible = engine.book.active.count_ones() as usize;
    engine.stats.sustained_chosen = engine.book.retained(p) as usize;
    if engine.stats.reused != 0 {
        let (root, both) = engine.book.affinity(p);
        engine.stats.kept = root as usize;
        engine.stats.kept_continuations = both as usize;
    }
    let handoffs = engine.handoffs();
    engine.result.plan = menu::decode(e.b, p.root);
    engine.result.responses = engine.stats.branches;
    let next = menu::decode(e.b, p.next);
    let later = menu::decode(e.b, p.later);
    let hints = memory::remember(e.b, e.c, &next, &later);
    let mut brakes = Vec::new();
    if p != before_march {
        for (i, act) in engine.result.plan.iter().enumerate() {
            if *act == Act::Guard && p.root[i] != book.scripts[0][i] {
                brakes.push(i);
            }
        }
    }
    Ok(Forecast {
        brakes,
        handoffs,
        decision: engine.result,
        next,
        later,
        hints,
        stats: engine.stats,
    })
}
