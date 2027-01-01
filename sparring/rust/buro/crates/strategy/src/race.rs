//! Short-horizon competition between two sieges. All clocks are relative to
//! this decision. Unknown survivor sites and an unseen mobile base cannot
//! be converted to a guaranteed elimination.
use std::cmp::Reverse;

pub const LIMIT: usize = 12;
pub const HORIZON: u32 = 1440;
pub const NEVER: u32 = 65535;
const BEAM: usize = 5;
const STRIDE: u32 = 16;

#[derive(Clone, Copy, Default, Debug)]
pub struct Salvo {
    pub arrive: u32,
    pub damage: u32,
    pub reload: u32,
}
impl Salvo {
    /// No roll-over from impossible or unobserved ammunition.
    fn landed(self, start: u32, at: u32, rounds: u32) -> u64 {
        let first = self.arrive.max(start);
        if self.reload == 0 || at < first {
            return 0;
        }
        let shots = ((at - first) / self.reload).saturating_add(1).min(rounds);
        u64::from(shots) * u64::from(self.damage)
    }
}

/// The first decision boundary at or before the deadline with sufficient
/// projected damage. Waiting for a later gun never delays earlier hits.
fn lethal_step(start: u32, end: u32, hp: u32, landed: impl Fn(u32) -> u64) -> Option<u32> {
    let mut hi = end / STRIDE;
    let mut lo = start.div_ceil(STRIDE);
    if hp == 0 || lo > hi || landed(hi * STRIDE) < u64::from(hp) {
        return None;
    }
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if landed(mid * STRIDE) >= u64::from(hp) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Some(lo * STRIDE)
}

/// Optimistic first loss of one site without counterfire or repairs.
/// Each element is a salvo and the number of complete bursts on hand.
/// The caller has already bounded the roster and checked routes.
pub fn first_breach(fire: &[(Salvo, u32)], hp: u32, start: u32, deadline: u32) -> Option<u32> {
    if fire.len() > 48 {
        return None;
    }
    lethal_step(start, deadline, hp, |at| {
        fire.iter().fold(0u64, |total, &(gun, rounds)| {
            total.saturating_add(gun.landed(start, at, rounds))
        })
    })
}
#[derive(Clone, Debug)]
pub struct Site {
    pub hp: u32,
    pub value: i32,
    /// Production and recurring value denied during this horizon.
    pub disruption: i32,
    pub reserve_hp: u32,
    pub fire: Vec<Salvo>,
    pub threat: u32,
    pub mobile: bool,
    pub required: bool,
}
#[derive(Default)]
pub struct Siege {
    pub sites: Vec<Site>,
    /// Lower-bound travel after destroying the previous site. Row-major.
    pub moves: Vec<u32>,
    pub hit_points: u32,
    /// Other defenders' estimated damage per 128 frames upon contact.
    pub guards: u32,
    pub incomplete: bool,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estimate {
    pub first: Option<usize>,
    pub first_at: Option<u32>,
    /// Time to clear the required, modeled sites under this hypothesis.
    pub clear: Option<u32>,
    pub removed: usize,
    pub value: i32,
    pub casualties: u32,
    pub nodes: usize,
}
#[derive(Clone, Copy, Debug)]
struct Line {
    last: usize,
    visited: u16,
    time: u32,
    end: Estimate,
}
impl Siege {
    fn valid(&self) -> bool {
        let n = self.sites.len();
        (1..=LIMIT).contains(&n)
            && self.moves.len() == n * n
            && self.hit_points > 0
            && self.hit_points <= 100_000_000
            && self.guards <= 10_000_000
            && self.sites.iter().all(|s| {
                s.hp > 0
                    && s.hp <= 1_000_000
                    && s.reserve_hp <= 1_000_000
                    && s.threat <= 10_000_000
                    && (0..=1000000).contains(&s.value)
                    && (0..=1000000).contains(&s.disruption)
                    && s.fire.len() <= 32
                    && s.fire.iter().all(|a| a.reload > 0 && a.damage <= 1_000_000)
            })
    }
    fn finish(&self, mut state: Line, i: usize, cautious: bool, all: u16) -> Option<Line> {
        let site = &self.sites[i];
        if state.visited & (1 << i) != 0 {
            return None;
        }
        let transfer = if state.visited == 0 {
            0
        } else {
            self.moves[state.last * self.sites.len() + i]
        };
        if transfer >= HORIZON {
            return None;
        }
        let arrive = site
            .fire
            .iter()
            .filter(|a| a.damage > 0)
            .map(|a| a.arrive)
            .min()?;
        if arrive >= HORIZON || site.mobile && arrive > if cautious { 48 } else { 160 } {
            return None;
        }
        let from = (state.time + transfer).max(arrive);
        let start = from + if cautious { 32 } else { 16 };
        if start > HORIZON {
            return None;
        }
        let hp = site.hp + if cautious { site.reserve_hp } else { 0 };
        // Fire from structures already removed is unavailable. Nearby mobile
        // defenders are counted once per interval, not once per new target.
        let opposition = self
            .sites
            .iter()
            .enumerate()
            .filter(|(j, _)| state.visited & (1 << j) == 0)
            .map(|(_, s)| s.threat)
            .sum::<u32>()
            + self.guards;
        let old = state.end.casualties;
        let attrition = |at: u32| {
            let elapsed = at.saturating_sub(from.saturating_sub(16));
            let damage = u64::from(opposition) * u64::from(elapsed) * if cautious { 5 } else { 3 }
                / (4 * 128);
            old.saturating_add(damage.min(100_000_000) as u32)
        };
        let landed = |at: u32| {
            let mut direct = 0u64;
            for gun in &site.fire {
                direct = direct.saturating_add(gun.landed(start, at, u32::MAX));
            }
            // Conservative stepwise loss of firepower. Use casualties at
            // contact rather than allowing late losses to undo earlier hits.
            direct.min(2_000_000_000) * u64::from(self.hit_points.saturating_sub(attrition(start)))
                / u64::from(self.hit_points)
        };
        let time = lethal_step(start, HORIZON, hp, landed)?;
        let damage = attrition(time);
        if damage >= self.hit_points {
            return None;
        }
        if state.visited == 0 {
            state.end.first = Some(i);
            state.end.first_at = Some(time);
        }
        state.visited |= 1 << i;
        state.last = i;
        state.time = time;
        state.end.removed += 1;
        state.end.value += site.value
            + ((i64::from(site.disruption) * i64::from(HORIZON - time)) / i64::from(HORIZON))
                as i32;
        state.end.casualties = damage;
        if !self.incomplete && all != 0 && state.visited & all == all {
            state.end.clear = Some(time);
        }
        Some(state)
    }

    pub fn estimate(&self, cautious: bool) -> Estimate {
        if !self.valid() {
            return Estimate::default();
        }
        let all = self.sites.iter().enumerate().fold(0u16, |mask, (i, s)| {
            if s.required { mask | (1 << i) } else { mask }
        });
        let root = Line {
            last: 0,
            visited: 0,
            time: 0,
            end: Estimate::default(),
        };
        let mut best = root;
        let mut beam = vec![root];
        let mut nodes = 0;
        let utility = |x: Line| {
            let elapsed = i64::from(x.time);
            let score = i64::from(x.end.value) * (2 * i64::from(HORIZON) - elapsed)
                / i64::from(HORIZON)
                - i64::from(x.end.casualties) * 1000 / i64::from(self.hit_points);
            (
                x.end.clear.is_some(),
                Reverse(x.end.clear.unwrap_or(NEVER)),
                score,
                Reverse(x.time),
            )
        };
        for _ in 0..self.sites.len() {
            let mut options = Vec::with_capacity(self.sites.len() * BEAM);
            for line in beam {
                for j in 0..self.sites.len() {
                    if line.visited & (1 << j) != 0 {
                        continue;
                    }
                    nodes += 1;
                    let Some(child) = self.finish(line, j, cautious, all) else {
                        continue;
                    };
                    if utility(child) > utility(best) {
                        best = child;
                    }
                    if child.end.clear.is_none() {
                        options.push(child);
                    }
                }
            }
            if options.is_empty() {
                break;
            }
            options.sort_by_key(|s| Reverse(utility(*s)));
            let mut next = Vec::with_capacity(BEAM);
            for s in options {
                if next
                    .iter()
                    .any(|t: &Line| t.visited == s.visited && t.last == s.last)
                {
                    continue;
                }
                next.push(s);
                if next.len() == BEAM {
                    break;
                }
            }
            beam = next;
        }
        best.end.nodes = nodes;
        best.end
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Defend,
    Race,
    Exchange,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Balance {
    pub attack: Estimate,
    pub threat: Estimate,
    /// First frame enough of our field force can actually return.
    pub relief: Option<u32>,
    pub short_game: Option<bool>,
    pub rivals: usize,
    /// Fresh evidence of other survivors, constructors, mines, or uncertainty.
    pub uncertainty: u32,
    pub fallback: bool,
    pub third_party: i32,
    pub surviving_field: i32,
    pub rebuilding: bool,
}

impl Balance {
    pub fn choice(self) -> Choice {
        let (Some(away), Some(home)) = (self.attack.first_at, self.threat.first_at) else {
            return Choice::Defend;
        };
        if self.rivals == 0 || self.short_game.is_none() || self.surviving_field < 400 || away > 800
        {
            return Choice::Defend;
        }
        let can_save = self.relief.is_some_and(|a| a.saturating_add(64) <= home);
        let short = self.short_game == Some(true);
        if short
            && self.rivals == 1
            && !self.rebuilding
            && let Some(finish) = self.attack.clear
            && finish.saturating_add(64).saturating_add(self.uncertainty)
                < self.threat.clear.unwrap_or(HORIZON)
            && (finish <= home.saturating_add(192) || !can_save)
        {
            return Choice::Race;
        }
        // An attack on the first rival can still leave other players alive.
        // Never spend the last known anchor in a multiplayer/partial trade.
        if (short || self.rivals > 1) && !self.fallback {
            return Choice::Defend;
        }
        if can_save
            || self.surviving_field < self.third_party.saturating_add(600)
            || self.uncertainty > 448
        {
            return Choice::Defend;
        }
        let cost = self.threat.value.max(500);
        let gain = self.attack.value.saturating_sub(self.third_party / 3);
        if i64::from(gain) * 4 > i64::from(cost) * 5 && away <= home.saturating_add(192) {
            Choice::Exchange
        } else {
            Choice::Defend
        }
    }
}
#[cfg(test)]
mod tests;
