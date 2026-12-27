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

#[derive(Debug, Clone)]
pub struct ForceEntry {
    pub profile: UnitProfile,
    /// Count in hundredths (100 = 1 full unit).
    pub count_hundredths: i32,
    /// Arrival offset in frames from engagement start (0 = already on field).
    pub arrival_frame: u32,
    /// Average HP percentage (1..=100).
    pub hp_pct: i32,
}

impl ForceEntry {
    pub fn single(profile: UnitProfile, count: i32) -> Self {
        Self {
            profile,
            count_hundredths: count.max(0) * 100,
            arrival_frame: 0,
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

    // Generalized Lanchester concentration factor: smooth interpolation between linear and square law.
    let conc_bonus_bps = (ctx.concentration_bps.clamp(10_000, 20_000) - 10_000) as i64;
    let own_micro = i64::from(ctx.own_micro_bps.clamp(5_000, 15_000));
    let enemy_micro = i64::from(ctx.enemy_micro_bps.clamp(5_000, 15_000));

    let dt = 100_i64;
    let mut t = 0_u32;
    let mut min_participation = 10_000_u32;

    while t < 3_600 {
        let own_alive: i64 = own_hp.iter().sum();
        let enemy_alive: i64 = enemy_hp.iter().sum();
        if own_alive <= 0 || enemy_alive <= 0 {
            break;
        }

        let active_own_units: i64 = own
            .iter()
            .enumerate()
            .filter(|&(i, e)| own_hp[i] > 0 && e.arrival_frame <= t && !e.profile.air)
            .map(|(i, e)| (own_hp[i] / i64::from(e.profile.hp.max(1)) + 99) / 100)
            .sum();

        // Compute focused damage dealt by own -> enemy in this 100-frame slice.
        let mut dmg_to_enemy = vec![0_i64; enemy.len()];
        for (i, o) in own.iter().enumerate() {
            if own_hp[i] <= 0 || o.arrival_frame > t {
                continue;
            }
            let unit_hp = i64::from(o.profile.hp.max(1));
            let live_count_hundredths = (own_hp[i] / unit_hp).max(1);
            let part = participation_bps(
                active_own_units,
                o.profile.range_cells,
                ctx.chokepoint_width,
                o.profile.air,
            );
            min_participation = min_participation.min(part as u32);
            // Concentration scaling boosts larger surviving groups according to generalized exponent.
            let group_scale =
                BPS + (conc_bonus_bps * (live_count_hundredths - 100).clamp(0, 800) / 800) / 3;
            let best_target = enemy
                .iter()
                .enumerate()
                .filter(|&(j, _)| enemy_hp[j] > 0)
                .map(|(j, d)| (j, pairwise_dps(&o.profile, &d.profile)))
                .max_by_key(|&(_, dps)| dps);
            if let Some((j, dps)) = best_target
                && dps > 0
            {
                let deal = dps * live_count_hundredths * dt / 1000 * part / BPS * own_micro / BPS
                    * group_scale
                    / BPS;
                dmg_to_enemy[j] += deal;
            }
        }

        let active_enemy_units: i64 = enemy
            .iter()
            .enumerate()
            .filter(|&(j, e)| enemy_hp[j] > 0 && e.arrival_frame <= t && !e.profile.air)
            .map(|(j, e)| (enemy_hp[j] / i64::from(e.profile.hp.max(1)) + 99) / 100)
            .sum();

        let mut dmg_to_own = vec![0_i64; own.len()];
        for (j, e) in enemy.iter().enumerate() {
            if enemy_hp[j] <= 0 || e.arrival_frame > t {
                continue;
            }
            let unit_hp = i64::from(e.profile.hp.max(1));
            let live_count_hundredths = (enemy_hp[j] / unit_hp).max(1);
            let part = participation_bps(
                active_enemy_units,
                e.profile.range_cells,
                ctx.chokepoint_width,
                e.profile.air,
            );
            let best_target = own
                .iter()
                .enumerate()
                .filter(|&(i, _)| own_hp[i] > 0)
                .map(|(i, o)| (i, pairwise_dps(&e.profile, &o.profile)))
                .max_by_key(|&(_, dps)| dps);
            if let Some((i, dps)) = best_target
                && dps > 0
            {
                let deal = dps * live_count_hundredths * dt / 1000 * part / BPS * enemy_micro / BPS;
                dmg_to_own[i] += deal;
            }
        }

        let mut any_progress = false;
        for (j, d) in dmg_to_enemy.into_iter().enumerate() {
            if d > 0 && enemy_hp[j] > 0 {
                enemy_hp[j] = (enemy_hp[j] - d).max(0);
                any_progress = true;
            }
        }
        for (i, d) in dmg_to_own.into_iter().enumerate() {
            if d > 0 && own_hp[i] > 0 {
                own_hp[i] = (own_hp[i] - d).max(0);
                any_progress = true;
            }
        }
        t += dt as u32;
        if !any_progress && t >= 400 {
            break;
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
