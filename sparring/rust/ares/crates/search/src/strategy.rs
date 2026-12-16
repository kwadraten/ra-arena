use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Algorithm {
    Script,
    Sss,
    Pgs,
    Uniform,
    #[default]
    Asymmetric,
}
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub algorithm: Algorithm,
    pub nodes: usize,
    pub free: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            algorithm: Algorithm::Asymmetric,
            nodes: 192,
            free: 4,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    pub plan: Vec<Act>,
    pub nodes: usize,
    pub responses: usize,
    pub pruned: usize,
    pub script_score: Option<i64>,
    pub score: Option<i64>,
    pub free: Vec<usize>,
    pub seed_nodes: usize,
    pub group_nodes: usize,
    pub individual_nodes: usize,
    pub expanded_nodes: usize,
}

struct Engine<'a> {
    battle: &'a Battle,
    result: Decision,
    work: Vec<Act>,
    cap: usize,
}
impl Engine<'_> {
    fn best(&self) -> i64 {
        self.result.score.unwrap_or(i64::MIN)
    }
    fn sample(&mut self) -> bool {
        if self.result.nodes >= self.cap
            || (self.work == self.result.plan && self.result.score.is_some())
        {
            return false;
        }
        let floor = self.best();
        let (value, count) = rollout::score(self.battle, &self.work, floor);
        self.result.nodes += 1;
        self.result.responses += count;
        self.result.pruned += usize::from(count == 1);
        if self.result.nodes == 1 {
            self.result.script_score = Some(value);
        }
        if value > floor {
            self.result.plan.copy_from_slice(&self.work);
            self.result.score = Some(value);
            return true;
        }
        false
    }
    fn scripts(&mut self, actors: &[usize]) {
        self.work.copy_from_slice(&self.result.plan);
        for slot in 0..5 {
            if self.result.nodes >= self.cap {
                break;
            }
            let menu = &self.battle.menus;
            if (0..slot).any(|old| {
                actors
                    .iter()
                    .all(|&i| menu[i].scripts[slot] == menu[i].scripts[old])
            }) {
                continue;
            }
            for &i in actors {
                self.work[i] = menu[i].scripts[slot];
            }
            self.sample();
        }
    }
    fn strata(&mut self, rank: &[usize]) {
        let mut done = Vec::new();
        for &i in rank {
            if self.result.nodes >= self.cap {
                break;
            }
            let group = self.battle.actors[i].group;
            if done.contains(&group) {
                continue;
            }
            done.push(group);
            let members: Vec<_> = rank
                .iter()
                .copied()
                .filter(|&j| self.battle.actors[j].group == group)
                .collect();
            self.scripts(&members);
        }
    }

    fn refine(&mut self, rank: &[usize]) {
        for &i in rank {
            if self.result.nodes >= self.cap {
                break;
            }
            self.scripts(&[i]);
        }
    }
    fn expand(&mut self, rank: &[usize]) {
        // Round robin over the ordered local menus to avoid spending the whole
        // second pass on the first unit. Restricted actors are frozen from here on.
        let base = self.result.plan.clone();
        let mut alternatives = Vec::new();
        for &i in rank {
            let menu = &self.battle.menus[i];
            let mut extra = Vec::new();
            for &act in &menu.legal {
                if !menu.scripts.contains(&act) && !extra.contains(&act) {
                    extra.push(act);
                }
            }
            if !extra.is_empty() {
                self.result.free.push(i);
                alternatives.push((i, extra));
            }
        }
        let max_depth = alternatives.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        let available = self.cap - self.result.nodes;
        let joint = if alternatives.len() >= 2 {
            available / 4
        } else {
            0
        };
        let end = self.cap - joint;
        'sweep: for depth in 0..max_depth {
            for (i, choices) in &alternatives {
                if self.result.nodes >= end {
                    break 'sweep;
                }
                let Some(&action) = choices.get(depth) else {
                    continue;
                };
                self.work.copy_from_slice(&self.result.plan);
                self.work[*i] = action;
                self.sample();
            }
        }
        // Joint deviations can clear two mutually blocking local decisions
        // that a single coordinate update cannot improve.
        for depth in 0..max_depth.min(5) {
            for (index, (i, ai)) in alternatives.iter().enumerate() {
                for (j, aj) in &alternatives[..index] {
                    for first in 0..=depth {
                        if self.result.nodes >= self.cap {
                            return;
                        }
                        let (Some(&x), Some(&y)) = (ai.get(first), aj.get(depth - first)) else {
                            continue;
                        };
                        self.work.copy_from_slice(&base);
                        self.work[*i] = x;
                        self.work[*j] = y;
                        self.sample();
                    }
                }
            }
        }
        for &i in &self.result.free.clone() {
            self.work.copy_from_slice(&self.result.plan);
            for &choice in &self.battle.menus[i].legal {
                if self.result.nodes >= self.cap {
                    return;
                }
                self.work[i] = choice;
                self.sample();
            }
        }
    }
}
pub(super) fn priority(b: &Battle, i: usize) -> i64 {
    let a = b.actors[i];
    let mut danger = 0;
    let mut swing = 0;
    for j in b.friendly..b.actors.len() {
        let other = b.actors[j];
        let dist = a.pos.distance(other.pos);
        let hit = b.hit(j, i);
        if hit.triggers() && dist <= hit.range + other.speed * 48 {
            danger = danger.max(
                i64::from(a.value) * i64::from(b.payload(j, i, hit, dist).min(a.hp))
                    / i64::from(a.hp),
            );
        }
        let h = b.hit(i, j);
        if h.triggers() && dist <= h.range + a.speed * 48 {
            swing = swing.max(
                i64::from(other.value) * i64::from(b.payload(i, j, h, dist).min(other.hp))
                    / i64::from(other.hp),
            );
        }
    }
    danger + swing + i64::from(a.urgency)
}
pub fn search(b: &Battle, cfg: Budget) -> Result<Decision, &'static str> {
    b.validate()?;
    if cfg.free > 8 || cfg.nodes > 4096 {
        return Err("budget");
    }
    let plan = b.menus.iter().map(|m| m.scripts[0]).collect::<Vec<_>>();
    let mut rank: Vec<_> = (0..plan.len()).collect();
    let mut e = Engine {
        battle: b,
        cap: cfg.nodes,
        work: plan.clone(),
        result: Decision {
            plan,
            ..Decision::default()
        },
    };
    if cfg.nodes == 0 || cfg.algorithm == Algorithm::Script {
        return Ok(e.result);
    }
    rank.sort_by_cached_key(|&i| std::cmp::Reverse(priority(b, i)));
    let expand = cfg.algorithm == Algorithm::Asymmetric && cfg.free > 0;
    let stage1 = if expand {
        (cfg.nodes / 2).max(1)
    } else {
        cfg.nodes
    };
    e.cap = stage1;
    e.scripts(&rank);
    e.result.seed_nodes = e.result.nodes;
    if cfg.algorithm != Algorithm::Pgs {
        if cfg.algorithm != Algorithm::Sss {
            e.cap = (stage1 / 3).max(e.result.nodes);
        }
        e.strata(&rank);
        e.cap = stage1;
    }
    e.result.group_nodes = e.result.nodes - e.result.seed_nodes;
    if cfg.algorithm != Algorithm::Sss {
        for _ in 0..2 {
            let before = e.best();
            e.refine(&rank);
            if before == e.best() || e.result.nodes == stage1 {
                break;
            }
        }
    }
    e.result.individual_nodes = e.result.nodes - e.result.seed_nodes - e.result.group_nodes;
    if expand && e.result.nodes < cfg.nodes {
        let prior = e.result.nodes;
        e.cap = cfg.nodes;
        rank.retain(|&i| {
            b.menus[i]
                .legal
                .iter()
                .any(|a| !b.menus[i].scripts.contains(a))
        });
        rank.truncate(cfg.free.min(cfg.nodes - prior));
        e.expand(&rank);
        e.result.expanded_nodes = e.result.nodes - prior;
    }
    Ok(e.result)
}
