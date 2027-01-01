//! Generalized Lanchester combat model for mixed-unit engagements.
//! Models armor/weapon interaction matrices, range standoff, chokepoint saturation,
//! staggered reinforcement arrivals, special mechanics, and online calibration.

pub const ARMOR_COUNT: usize = 11;
const BPS: i64 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitProfile {
    pub id: u16,
    pub cost: i32,
    pub hp: i32,
    pub armor: usize,
    pub range_cells: i32,
    pub speed: i32,
    pub air: bool,
    pub naval: bool,
    pub building: bool,
    pub can_hit_ground: bool,
    pub can_hit_air: bool,
    pub vs_ground_dps: [i32; ARMOR_COUNT],
    pub vs_air_dps: [i32; ARMOR_COUNT],
    pub control_slots: i32,
    pub immune_psionics: bool,
    pub parasite: bool,
    pub crusher: bool,
    pub omni_crusher: bool,
    pub crushable: bool,
    pub omni_resistant: bool,
    pub splash_bps: i32,
}

impl Default for UnitProfile {
    fn default() -> Self {
        Self {
            id: 0,
            cost: 500,
            hp: 200,
            armor: 0,
            range_cells: 4,
            speed: 6,
            air: false,
            naval: false,
            building: false,
            can_hit_ground: true,
            can_hit_air: false,
            vs_ground_dps: [0; ARMOR_COUNT],
            vs_air_dps: [0; ARMOR_COUNT],
            control_slots: 0,
            immune_psionics: false,
            parasite: false,
            crusher: false,
            omni_crusher: false,
            crushable: false,
            omni_resistant: false,
            splash_bps: 0,
        }
    }
}

/// The opening exchange, in game frames, at the resolution used by the model.
pub const OPENING_FRAMES: u32 = 100;

#[derive(Debug, Clone)]
pub struct ForceEntry {
    pub profile: UnitProfile,
    /// Count in hundredths (100 = 1 full unit).
    pub count_hundredths: i32,
    /// Arrival offset in frames from engagement start (0 = already on field).
    pub arrival_frame: u32,
    /// Time lost to range and readiness in the first exchange. The rank
    /// is still a target from arrival, unlike an absent reinforcement.
    pub opening_delay: u32,
    /// Average HP percentage (1..=100).
    pub hp_pct: i32,
}

impl ForceEntry {
    pub fn single(profile: UnitProfile, count: i32) -> Self {
        Self {
            profile,
            count_hundredths: count.max(0) * 100,
            arrival_frame: 0,
            opening_delay: 0,
            hp_pct: 100,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EngagementContext {
    /// Width of the chokepoint in cells (e.g. 2 for narrow bridge/ramp, 16+ for open plain).
    pub chokepoint_width: i32,
    /// Calibrated micro efficiency in bps (10_000 = baseline 1.0x).
    pub own_micro_bps: i32,
    /// Enemy micro efficiency in bps (10_000 = baseline 1.0x).
    pub enemy_micro_bps: i32,
    /// Generalized Lanchester concentration exponent in bps (10_000 = linear, 20_000 = square law).
    pub concentration_bps: i32,
}

impl Default for EngagementContext {
    fn default() -> Self {
        Self {
            chokepoint_width: 12,
            own_micro_bps: 10_000,
            enemy_micro_bps: 10_000,
            concentration_bps: 18_000,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Loss,
    #[default]
    Stalemate,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrontDeficits {
    pub ground_gap: i64,
    pub anti_air_gap: i64,
    pub siege_gap: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BattlePrediction {
    pub outcome: Outcome,
    pub win_prob_bps: u32,
    pub own_remaining_value: i64,
    pub enemy_remaining_value: i64,
    pub duration_frames: u32,
    pub effective_participation_bps: u32,
    pub deficits: FrontDeficits,
}

/// Pairwise effective DPS (damage per 1000 frames) from `attacker` to `defender`,
/// accounting for domain, armor, range standoff, splash, and special effects.
pub fn pairwise_dps(attacker: &UnitProfile, defender: &UnitProfile) -> i64 {
    if defender.air && !attacker.can_hit_air {
        return 0;
    }
    if !defender.air && !attacker.can_hit_ground {
        return 0;
    }
    let armor = defender.armor.min(ARMOR_COUNT - 1);
    let mut base = if defender.air {
        i64::from(attacker.vs_air_dps[armor].max(0))
    } else {
        i64::from(attacker.vs_ground_dps[armor].max(0))
    };

    // Special mechanics: mind control, terror drone parasite, vehicle crush.
    if attacker.control_slots > 0 && !defender.immune_psionics && !defender.building {
        base = base.max(i64::from(defender.hp.max(100)) * 2 / 3);
    }
    if attacker.parasite && !defender.building && !defender.air {
        base = base.max(i64::from(defender.hp.max(100)) / 3);
    }
    let crush =
        attacker.crusher && defender.crushable || attacker.omni_crusher && !defender.omni_resistant;
    if crush && !defender.air && !defender.building {
        base = base.max(i64::from(defender.hp.max(50)) * 2);
    }
    if base <= 0 {
        return 0;
    }

    // Range standoff bonus: longer-range units deal extra opening damage before short-range closes.
    let range_diff = (attacker.range_cells - defender.range_cells).clamp(-8, 12);
    let range_mult = if range_diff > 0 && !defender.building {
        10_000 + i64::from(range_diff) * 450
    } else if range_diff > 0 && defender.building {
        10_000 + i64::from(range_diff) * 700
    } else {
        10_000
    };

    let splash_mult = if !defender.building && attacker.splash_bps > 0 {
        10_000 + i64::from(attacker.splash_bps.min(5_000))
    } else {
        10_000
    };

    (base * range_mult / BPS * splash_mult / BPS).clamp(1, 200_000)
}

/// Computes effective frontline participation ratio (bps) given unit count, range, and chokepoint width.
pub fn participation_bps(
    active_units: i64,
    range_cells: i32,
    chokepoint_width: i32,
    air: bool,
) -> i64 {
    if air || active_units <= 1 {
        return BPS;
    }
    let width = i64::from(chokepoint_width.clamp(1, 32));
    // Longer-range units stack deeper behind the choke without blocking each other.
    let depth = i64::from((range_cells / 2).clamp(1, 6));
    let slots = (width * depth).max(1);
    if active_units <= slots {
        BPS
    } else {
        (slots * BPS / active_units).clamp(2_000, BPS)
    }
}

/// A firing interval uses one frozen state for both players. Positions are
/// represented by entry times. A reserve cannot fire or absorb fire until
/// it has reached the local battle.
#[derive(Clone, Copy)]
struct Roster<'a> {
    units: &'a [ForceEntry],
    hp: &'a [i64],
}

impl Roster<'_> {
    fn present(self, i: usize, t: u32) -> bool {
        self.hp[i] > 0 && self.units[i].arrival_frame <= t
    }

    fn fire(
        self,
        foe: Self,
        ctx: &EngagementContext,
        micro: i32,
        interval: std::ops::Range<u32>,
        damage: &mut [i64],
        targets: &mut [Option<(usize, i64)>],
    ) -> u32 {
        let t = interval.start;
        let strength = i64::from(micro.clamp(5000, 15000));
        let concentration = i64::from(ctx.concentration_bps.clamp(10000, 20000) - 10000);
        damage.fill(0);
        let active = self
            .units
            .iter()
            .enumerate()
            .filter(|&(i, u)| self.present(i, t) && !u.profile.air)
            .map(|(i, u)| (self.hp[i] / i64::from(u.profile.hp.max(1)) + 99) / 100)
            .sum();
        let mut minimum = BPS;
        for (i, u) in self.units.iter().enumerate() {
            let start = t.max(u.opening_delay.min(OPENING_FRAMES));
            if !self.present(i, t) || start >= interval.end {
                continue;
            }
            let dt = i64::from(interval.end - start);
            // Between arrivals the target set only shrinks. DPS depends
            // on profiles, so a surviving maximum keeps the same tie-break.
            if targets[i].is_none_or(|(j, _)| !foe.present(j, t)) {
                targets[i] = foe
                    .units
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| foe.present(j, t))
                    .map(|(j, v)| (j, pairwise_dps(&u.profile, &v.profile)))
                    .max_by_key(|&(_, dps)| dps);
            }
            let Some((index, dps)) = targets[i] else {
                continue;
            };
            if dps == 0 {
                continue;
            }
            let count = (self.hp[i] / i64::from(u.profile.hp.max(1))).max(1);
            let part = participation_bps(
                active,
                u.profile.range_cells,
                ctx.chokepoint_width,
                u.profile.air,
            );
            minimum = minimum.min(part);
            let scale = BPS + (concentration * (count - 100).clamp(0, 800) / 800) / 3;
            let hit = dps * count * dt / 1000 * part / BPS * strength / BPS * scale / BPS;
            damage[index] += hit;
        }
        minimum as u32
    }
}

fn apply(hp: &mut [i64], damage: &[i64]) -> bool {
    let mut changed = false;
    for (life, &hit) in hp.iter_mut().zip(damage) {
        if hit > 0 {
            *life = (*life - hit).max(0);
            changed = true;
        }
    }
    changed
}

/// Evaluates a mixed-unit engagement over time (up to 3600 frames) with staggered arrivals.
pub fn evaluate(
    own: &[ForceEntry],
    enemy: &[ForceEntry],
    ctx: &EngagementContext,
) -> BattlePrediction {
    evaluate_with_survival(own, enemy, ctx, &mut [])
}

/// As in `evaluate`, optionally returning the fraction of each friendly
/// entry's initial hit points left in basis points, in input order. Damage
/// to an escort must not be charged to a surviving siege unit, or vice versa.
pub fn evaluate_with_survival(
    own: &[ForceEntry],
    enemy: &[ForceEntry],
    ctx: &EngagementContext,
    survival: &mut [i64],
) -> BattlePrediction {
    survival.fill(0);
    if own.is_empty() && enemy.is_empty() {
        return BattlePrediction::default();
    }
    if own.is_empty() {
        let e_val: i64 = enemy
            .iter()
            .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100)
            .sum();
        return BattlePrediction {
            outcome: Outcome::Loss,
            win_prob_bps: 0,
            enemy_remaining_value: e_val,
            ..Default::default()
        };
    }
    if enemy.is_empty() {
        for (slot, e) in survival.iter_mut().zip(own) {
            if e.count_hundredths > 0 {
                *slot = BPS;
            }
        }
        let o_val: i64 = own
            .iter()
            .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100)
            .sum();
        return BattlePrediction {
            outcome: Outcome::Win,
            win_prob_bps: 10_000,
            own_remaining_value: o_val,
            ..Default::default()
        };
    }

    // Track remaining total HP per entry (scaled by 100 for precision).
    let mut own_hp: Vec<i64> = own
        .iter()
        .map(|e| {
            i64::from(e.profile.hp.max(1))
                * i64::from(e.count_hundredths.max(0))
                * i64::from(e.hp_pct.clamp(1, 100))
                / 100
        })
        .collect();
    let mut enemy_hp: Vec<i64> = enemy
        .iter()
        .map(|e| {
            i64::from(e.profile.hp.max(1))
                * i64::from(e.count_hundredths.max(0))
                * i64::from(e.hp_pct.clamp(1, 100))
                / 100
        })
        .collect();

    let mut own_initial_val = 0_i64;
    for (i, e) in own.iter().enumerate() {
        if own_hp[i] > 0 {
            own_initial_val +=
                i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths.max(0)) / 100;
        }
    }
    let mut enemy_initial_val = 0_i64;
    for (i, e) in enemy.iter().enumerate() {
        if enemy_hp[i] > 0 {
            enemy_initial_val +=
                i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths.max(0)) / 100;
        }
    }

    const HORIZON: u32 = 3600;
    let mut t = 0_u32;
    let mut min_participation = BPS as u32;
    let mut outgoing = vec![0; enemy.len()];
    let mut incoming = vec![0; own.len()];
    let mut targets = vec![None; own.len() + enemy.len()];
    let (own_targets, enemy_targets) = targets.split_at_mut(own.len());
    let mut arrivals = own
        .iter()
        .chain(enemy)
        .map(|e| e.arrival_frame)
        .filter(|&f| f > 0 && f < HORIZON)
        .collect::<Vec<_>>();
    arrivals.sort_unstable();
    arrivals.dedup();
    let mut arrivals = arrivals.into_iter().peekable();
    while t < HORIZON && own_hp.iter().any(|&h| h > 0) && enemy_hp.iter().any(|&h| h > 0) {
        if arrivals.peek() == Some(&t) {
            arrivals.next();
            if enemy.iter().any(|e| e.arrival_frame == t) {
                own_targets.fill(None);
            }
            if own.iter().any(|e| e.arrival_frame == t) {
                enemy_targets.fill(None);
            }
        }
        let next = arrivals.peek().copied().unwrap_or(HORIZON);
        let end = (t + OPENING_FRAMES).min(next);
        let ours = Roster {
            units: own,
            hp: &own_hp,
        };
        let theirs = Roster {
            units: enemy,
            hp: &enemy_hp,
        };
        let participation = ours.fire(
            theirs,
            ctx,
            ctx.own_micro_bps,
            t..end,
            &mut outgoing,
            own_targets,
        );
        theirs.fire(
            ours,
            ctx,
            ctx.enemy_micro_bps,
            t..end,
            &mut incoming,
            enemy_targets,
        );
        min_participation = min_participation.min(participation);
        let hit_foe = apply(&mut enemy_hp, &outgoing);
        let hit_own = apply(&mut own_hp, &incoming);
        let opening = t < OPENING_FRAMES;
        t = end;
        if !opening && !hit_foe && !hit_own {
            if next < HORIZON {
                t = next;
            } else if t >= 400 {
                break;
            }
        }
    }

    let mut own_rem_val = 0_i64;
    for (i, e) in own.iter().enumerate() {
        let full = i64::from(e.profile.hp.max(1)) * i64::from(e.count_hundredths.max(1));
        if own_hp[i] > 0 && full > 0 {
            let val = i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100;
            own_rem_val += val * own_hp[i] / full;
            if let Some(slot) = survival.get_mut(i) {
                let before = full * i64::from(e.hp_pct.clamp(1, 100)) / 100;
                *slot = (own_hp[i] * BPS / before.max(1)).min(BPS);
            }
        }
    }
    let mut enemy_rem_val = 0_i64;
    for (j, e) in enemy.iter().enumerate() {
        let full = i64::from(e.profile.hp.max(1)) * i64::from(e.count_hundredths.max(1));
        if enemy_hp[j] > 0 && full > 0 {
            let val = i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100;
            enemy_rem_val += val * enemy_hp[j] / full;
        }
    }

    let own_lost = (own_initial_val - own_rem_val).max(0);
    let enemy_lost = (enemy_initial_val - enemy_rem_val).max(0);
    let (outcome, win_prob_bps) = if enemy_rem_val == 0 && own_rem_val > 0 {
        (Outcome::Win, 9_500)
    } else if own_rem_val == 0 && enemy_rem_val > 0 {
        (Outcome::Loss, 500)
    } else if enemy_lost > own_lost * 5 / 4 && own_rem_val > enemy_rem_val {
        (Outcome::Win, 7_500)
    } else if own_lost > enemy_lost * 5 / 4 && enemy_rem_val > own_rem_val {
        (Outcome::Loss, 2_500)
    } else {
        (Outcome::Stalemate, 5_000)
    };

    // Diagnose front deficits so production can pivot to anti-air or siege.
    let enemy_air_val: i64 = enemy
        .iter()
        .enumerate()
        .filter(|&(j, e)| enemy_hp[j] > 0 && e.profile.air)
        .map(|(j, e)| {
            let full = i64::from(e.profile.hp.max(1)) * i64::from(e.count_hundredths.max(1));
            i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100 * enemy_hp[j]
                / full.max(1)
        })
        .sum();
    let enemy_def_val: i64 = enemy
        .iter()
        .enumerate()
        .filter(|&(j, e)| enemy_hp[j] > 0 && e.profile.building && e.profile.range_cells >= 6)
        .map(|(j, e)| {
            let full = i64::from(e.profile.hp.max(1)) * i64::from(e.count_hundredths.max(1));
            i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100 * enemy_hp[j]
                / full.max(1)
        })
        .sum();
    let own_aa_val: i64 = own
        .iter()
        .filter(|e| e.profile.can_hit_air)
        .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100)
        .sum();
    let own_siege_val: i64 = own
        .iter()
        .filter(|e| e.profile.range_cells >= 7)
        .map(|e| i64::from(e.profile.cost.max(0)) * i64::from(e.count_hundredths) / 100)
        .sum();

    BattlePrediction {
        outcome,
        win_prob_bps,
        own_remaining_value: own_rem_val,
        enemy_remaining_value: enemy_rem_val,
        duration_frames: t,
        effective_participation_bps: min_participation,
        deficits: FrontDeficits {
            ground_gap: (enemy_rem_val - own_rem_val).max(0),
            anti_air_gap: (enemy_air_val - own_aa_val).max(0),
            siege_gap: (enemy_def_val - own_siege_val).max(0),
        },
    }
}

/// Marginal Lanchester counter score per 1000 credits for adding one candidate unit against `enemy`.
pub fn marginal_counter_score(candidate: &UnitProfile, enemy: &[ForceEntry]) -> i64 {
    if enemy.is_empty() || candidate.cost <= 0 {
        return 0;
    }
    let mut total = 0_i64;
    for e in enemy {
        let count = i64::from(e.count_hundredths.max(0));
        if count == 0 {
            continue;
        }
        let deal = pairwise_dps(candidate, &e.profile);
        let take = pairwise_dps(&e.profile, candidate).max(1);
        let eff = deal * i64::from(candidate.hp.max(50)) / take;
        total += eff * count / 100;
    }
    (total * 1000 / i64::from(candidate.cost.max(1))).clamp(0, 500_000)
}

/// Online calibrator that adjusts `micro_efficiency_bps` from observed vs predicted trade ratios.
#[derive(Debug, Clone, Copy)]
pub struct LanchesterCalibrator {
    pub micro_efficiency_bps: i32,
    pub samples: u32,
}

impl Default for LanchesterCalibrator {
    fn default() -> Self {
        Self {
            micro_efficiency_bps: 10_000,
            samples: 0,
        }
    }
}

impl LanchesterCalibrator {
    pub fn record_trade(&mut self, predicted_own_loss: i64, actual_own_loss: i64) {
        if predicted_own_loss <= 100 || actual_own_loss < 0 {
            return;
        }
        self.samples = self.samples.saturating_add(1);
        // If actual losses are lower than predicted, our micro efficiency is > 1.0x.
        let ratio = (predicted_own_loss * 10_000 / actual_own_loss.max(100)).clamp(6_500, 13_500);
        let updated = (i64::from(self.micro_efficiency_bps) * 4 + ratio) / 5;
        self.micro_efficiency_bps = updated.clamp(6_500, 13_500) as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tank() -> UnitProfile {
        UnitProfile {
            id: 1,
            cost: 900,
            hp: 400,
            armor: 5,
            range_cells: 5,
            speed: 6,
            can_hit_ground: true,
            can_hit_air: false,
            vs_ground_dps: [40; ARMOR_COUNT],
            ..Default::default()
        }
    }

    fn flak() -> UnitProfile {
        UnitProfile {
            id: 2,
            cost: 500,
            hp: 200,
            armor: 4,
            range_cells: 6,
            speed: 8,
            can_hit_ground: true,
            can_hit_air: true,
            vs_ground_dps: [15; ARMOR_COUNT],
            vs_air_dps: [45; ARMOR_COUNT],
            ..Default::default()
        }
    }

    fn kirov() -> UnitProfile {
        UnitProfile {
            id: 3,
            cost: 2000,
            hp: 2000,
            armor: 5,
            range_cells: 2,
            speed: 4,
            air: true,
            can_hit_ground: true,
            can_hit_air: false,
            vs_ground_dps: [180; ARMOR_COUNT],
            ..Default::default()
        }
    }

    #[test]
    fn exchanging_sides_swaps_losses_even_with_concentration_and_micro() {
        let first = [ForceEntry::single(tank(), 10)];
        let equal = evaluate(&first, &first, &EngagementContext::default());
        assert_eq!(
            equal.own_remaining_value, equal.enemy_remaining_value,
            "{equal:?}"
        );
        assert_eq!(equal.win_prob_bps, 5000);
        let other = [ForceEntry::single(tank(), 8), ForceEntry::single(flak(), 4)];
        for width in [1, 6, 24] {
            let a = EngagementContext {
                own_micro_bps: 11500,
                enemy_micro_bps: 9000,
                chokepoint_width: width,
                ..Default::default()
            };
            let b = EngagementContext {
                own_micro_bps: 9000,
                enemy_micro_bps: 11500,
                ..a
            };
            let x = evaluate(&first, &other, &a);
            let y = evaluate(&other, &first, &b);
            assert_eq!(x.duration_frames, y.duration_frames, "width {width}");
            assert_eq!(
                x.own_remaining_value, y.enemy_remaining_value,
                "width {width}"
            );
            assert_eq!(
                x.enemy_remaining_value, y.own_remaining_value,
                "width {width}"
            );
            assert_eq!(x.win_prob_bps + y.win_prob_bps, 10000, "width {width}");
        }
    }

    #[test]
    fn exposed_late_shooters_lose_the_first_exchange_but_are_still_targets() {
        let mut cannon = tank();
        cannon.vs_ground_dps = [1200; ARMOR_COUNT];
        let rank = |delay| ForceEntry {
            opening_delay: delay,
            ..ForceEntry::single(cannon.clone(), 10)
        };
        let ctx = EngagementContext::default();
        let duel = |a, b| evaluate(&[rank(a)], &[rank(b)], &ctx);
        let even = duel(0, 0);
        let better = duel(20, 60);
        let worse = duel(60, 20);
        assert_eq!(even.win_prob_bps, 5000);
        assert!(
            better.own_remaining_value > better.enemy_remaining_value,
            "{better:?}"
        );
        assert_eq!(better.own_remaining_value, worse.enemy_remaining_value);
        assert_eq!(better.win_prob_bps + worse.win_prob_bps, 10000);
        assert!(duel(0, 100).own_remaining_value > better.own_remaining_value);
        assert_eq!(
            duel(0, 100).own_remaining_value,
            duel(0, u32::MAX).own_remaining_value
        );
        assert_eq!(
            duel(100, 100).duration_frames,
            even.duration_frames + OPENING_FRAMES
        );
    }

    #[test]
    fn two_cold_lines_must_start_firing_before_a_distant_reserve_arrives() {
        let mut gun = tank();
        gun.vs_ground_dps = [100_000; ARMOR_COUNT];
        let mut late = ForceEntry::single(gun, 1);
        late.opening_delay = OPENING_FRAMES;
        let mut wave = late.clone();
        wave.arrival_frame = 1900;
        let p = evaluate(
            &[late.clone(), wave],
            &[late],
            &EngagementContext::default(),
        );
        assert_eq!(p.duration_frames, 200, "{p:?}");
        assert_eq!(p.own_remaining_value, 900);
    }

    #[test]
    fn no_damage_before_arrival_or_after_horizon_and_no_premature_stalemate() {
        let mut cannon = tank();
        cannon.vs_ground_dps = [100_000; ARMOR_COUNT];
        let guards = [ForceEntry::single(cannon, 1)];
        let mut wave = ForceEntry::single(tank(), 1);
        wave.profile.can_hit_ground = false;
        let ctx = EngagementContext::default();
        for eta in [1, 65, 100, 517, 1200, 3179] {
            wave.arrival_frame = eta;
            let p = evaluate(std::slice::from_ref(&wave), &guards, &ctx);
            assert_eq!(p.duration_frames, eta + 100, "{eta}, {p:?}");
            assert_eq!(p.own_remaining_value, 0);
            assert_eq!(p.enemy_remaining_value, 900);
        }
        wave.arrival_frame = 3600;
        let mut shares = [1];
        let p = evaluate_with_survival(&[wave], &guards, &ctx, &mut shares);
        assert_eq!(shares, [10_000]);
        assert_eq!(p.own_remaining_value, 900);
        assert_eq!(p.outcome, Outcome::Stalemate);
    }

    #[test]
    fn off_map_reserves_are_neither_targets_nor_cover_for_the_vanguard() {
        let mut gun = tank();
        gun.vs_ground_dps = [0; ARMOR_COUNT];
        gun.vs_ground_dps[4] = 90_000;
        gun.vs_ground_dps[5] = 110_000;
        let mut reserve = ForceEntry::single(tank(), 3);
        reserve.arrival_frame = 4000;
        let mut front = ForceEntry::single(flak(), 1);
        front.profile.can_hit_ground = false;
        let mut shares = [0; 2];
        let p = evaluate_with_survival(
            &[front, reserve],
            &[ForceEntry::single(gun, 1)],
            &EngagementContext::default(),
            &mut shares,
        );
        assert_eq!(shares, [0, 10_000], "{p:?}");
        assert_eq!(p.own_remaining_value, 2700);
    }

    #[test]
    fn arrivals_break_ties_and_fire_returns_to_the_best_surviving_rank() {
        let mut gun = tank();
        gun.vs_ground_dps[5] = 10;
        gun.vs_ground_dps[4] = 20;
        let guns = [ForceEntry::single(gun, 1)];
        let guard = |armor, arrival_frame, hp_pct| ForceEntry {
            arrival_frame,
            hp_pct,
            ..ForceEntry::single(
                UnitProfile {
                    armor,
                    hp: 100,
                    cost: 100,
                    can_hit_ground: false,
                    ..tank()
                },
                1,
            )
        };
        let ctx = EngagementContext::default();
        // The first two lose 1 HP each. The last entry wins equal-DPS ties.
        // At 200 the third takes 2 HP per round. If it falls after five
        // rounds, the remaining 29 hit the second entry again.
        for (hp, expected, value) in [(100, [9900, 9900, 3200], 230), (10, [9900, 7000, 0], 169)] {
            let guards = [guard(5, 0, 100), guard(5, 100, 100), guard(4, 200, hp)];
            let mut left = [0; 3];
            let p = evaluate_with_survival(&guards, &guns, &ctx, &mut left);
            assert_eq!(left, expected, "hp={hp}, {p:?}");
            assert_eq!(p.own_remaining_value, value, "hp={hp}");
            assert_eq!(
                evaluate(&guns, &guards, &ctx).enemy_remaining_value,
                value,
                "hp={hp}"
            );
        }
    }

    #[test]
    fn a_harmless_matchup_expires_when_a_vulnerable_rank_arrives() {
        let mut gun = tank();
        gun.vs_ground_dps[5] = 0;
        gun.vs_ground_dps[4] = 100_000;
        let mut inert = ForceEntry::single(tank(), 1);
        inert.profile.can_hit_ground = false;
        let mut exposed = inert.clone();
        exposed.profile.armor = 4;
        exposed.arrival_frame = 557;
        let mut left = [0; 2];
        let p = evaluate_with_survival(
            &[inert, exposed],
            &[ForceEntry::single(gun, 1)],
            &EngagementContext::default(),
            &mut left,
        );
        assert_eq!(left, [10_000, 0], "{p:?}");
        assert_eq!(p.duration_frames, 757, "{p:?}");
    }

    #[test]
    fn surviving_fire_is_tracked_per_rank_and_reset_between_battles() {
        let mut gun = tank();
        gun.vs_ground_dps[5] = 100_000;
        gun.vs_ground_dps[4] = 0;
        let own = [ForceEntry::single(tank(), 1), ForceEntry::single(flak(), 1)];
        let enemy = [ForceEntry::single(gun, 1)];
        let mut left = [0; 2];
        let ctx = EngagementContext::default();
        let p = evaluate_with_survival(&own, &enemy, &ctx, &mut left);
        assert_eq!(left, [0, 10_000]);
        assert_eq!(p, evaluate(&own, &enemy, &ctx));
        evaluate_with_survival(&own, &[], &ctx, &mut left);
        assert_eq!(left, [10_000, 10_000]);
        evaluate_with_survival(&[], &enemy, &ctx, &mut left);
        assert_eq!(left, [0, 0]);
    }

    #[test]
    fn anti_air_beats_air_while_ground_only_tanks_lose_and_report_aa_deficit() {
        let tanks_only = vec![ForceEntry::single(tank(), 6)];
        let kirovs = vec![ForceEntry::single(kirov(), 2)];
        let loss = evaluate(&tanks_only, &kirovs, &EngagementContext::default());
        assert_eq!(loss.outcome, Outcome::Loss);
        assert!(loss.deficits.anti_air_gap > 0);

        let with_aa = vec![ForceEntry::single(flak(), 14)];
        let win = evaluate(&with_aa, &kirovs, &EngagementContext::default());
        assert_eq!(win.outcome, Outcome::Win);
        assert!(win.own_remaining_value > 0);
    }

    #[test]
    fn chokepoint_saturation_and_late_reinforcements_reduce_advantage() {
        let open = EngagementContext {
            chokepoint_width: 16,
            ..Default::default()
        };
        let narrow = EngagementContext {
            chokepoint_width: 2,
            ..Default::default()
        };
        let own = vec![ForceEntry::single(tank(), 10)];
        let enemy = vec![ForceEntry::single(tank(), 7)];
        let r_open = evaluate(&own, &enemy, &open);
        let r_narrow = evaluate(&own, &enemy, &narrow);
        assert!(r_narrow.effective_participation_bps < r_open.effective_participation_bps);
        assert!(r_narrow.duration_frames >= r_open.duration_frames);

        // Staggered arrival (half arrive late at 1200 frames) performs worse than concentrated arrival.
        let staggered = vec![
            ForceEntry::single(tank(), 5),
            ForceEntry {
                profile: tank(),
                count_hundredths: 500,
                arrival_frame: 1200,
                opening_delay: 0,
                hp_pct: 100,
            },
        ];
        let r_stag = evaluate(&staggered, &enemy, &open);
        assert!(r_stag.own_remaining_value < r_open.own_remaining_value);
    }

    #[test]
    fn calibrator_adjusts_micro_efficiency_within_bounds() {
        let mut cal = LanchesterCalibrator::default();
        for _ in 0..5 {
            cal.record_trade(2000, 1000);
        }
        assert!(cal.micro_efficiency_bps > 10_000);
        assert!(cal.micro_efficiency_bps <= 13_500);
    }
}
