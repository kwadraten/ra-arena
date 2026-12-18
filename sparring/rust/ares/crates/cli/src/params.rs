//! Tunable parameter registry. One table drives the CLI flags, the
//! `--describe` document and offline tuning, so experiments need no rebuild.
use crate::options::MODULES;
use sha2::{Digest, Sha256};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Linear,
}
impl Scale {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Linear => "linear",
        }
    }
}

pub struct Spec {
    pub name: &'static str,
    pub module: Option<&'static str>,
    pub default: i32,
    pub min: i32,
    pub max: i32,
    pub scale: Scale,
    pub unit: &'static str,
    pub doc: &'static str,
}

macro_rules! registry {
    ($(($variant:ident, $name:literal, $module:expr, $default:expr, $min:expr, $max:expr, $unit:literal, $doc:literal);)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum P {
            $($variant),*
        }
        pub const SPECS: &[Spec] = &[
            $(Spec {
                name: $name,
                module: $module,
                default: $default,
                min: $min,
                max: $max,
                scale: Scale::Linear,
                unit: $unit,
                doc: $doc,
            }),*
        ];
    };
}

registry! {
    (EconomyReserveCalm, "economy.reserve_calm", None, 1200, 0, 6000, "credits", "cash floor under normal pressure");
    (EconomyReservePressure, "economy.reserve_pressure", None, 1800, 0, 6000, "credits", "cash floor with pressure style");
    (EconomyReserveDanger, "economy.reserve_danger", None, 2200, 0, 6000, "credits", "cash floor when the base is in danger");
    (EconomyRepairHpCritical, "economy.repair_hp_critical", None, 100, 0, 100, "pct", "health below which a critical building is repaired immediately");
    (EconomyRepairHpNormal, "economy.repair_hp_normal", None, 85, 0, 100, "pct", "health below which a normal building is repaired");
    (EconomyRepairInstallmentsCritical, "economy.repair_installments_critical", None, 2, 0, 10, "count", "repair installments held for a critical building");
    (EconomyRepairInstallmentsNormal, "economy.repair_installments_normal", None, 4, 0, 10, "count", "repair installments held for a normal building");
    (EconomyRepairInstallmentFloor, "economy.repair_installment_floor", None, 100, 0, 2000, "credits", "minimum cash held for a normal building repair");
    (EconomyAllocateWindow, "economy.allocate_window", None, 384, 0, 3600, "frames", "forecast window for production allocation");
    (EconomyUrgentPriority, "economy.allocate_urgent_priority", None, 235, 0, 255, "priority", "priority at or above which a request ignores available cash");
    (EconomyUrgentVehiclePriority, "economy.allocate_urgent_vehicle_priority", None, 220, 0, 255, "priority", "vehicle priority at or above which a request ignores available cash");
    (EconomyPowerCashGate, "economy.power_cash_gate", None, 600, 0, 6000, "credits", "cash gate on an uncovered power shortage");
    (EconomyNuclearCashGate, "economy.nuclear_cash_gate", None, 2200, 0, 6000, "credits", "cash above which the nuclear reactor is preferred");
    (EconomyPowerRadarTanks, "economy.power_radar_tanks", None, 2, 0, 12, "count", "tanks that make a radar the next power target");
    (EconomyPowerRadarSiegeTanks, "economy.power_radar_siege_tanks", None, 1, 0, 12, "count", "siege tanks that make a radar the next power target");
    (EconomyPowerLabTanks, "economy.power_lab_tanks", None, 4, 0, 12, "count", "tanks that make a lab the next power target");
    (EconomyPowerLabSiegeTanks, "economy.power_lab_siege_tanks", None, 2, 0, 12, "count", "siege tanks that make a lab the next power target");
    (EconomyPowerSiegeCash, "economy.power_siege_cash", None, 2000, 0, 6000, "credits", "cash above which the siege cannon becomes a power target");
    (EconomyAirfieldRadarCash, "economy.airfield_radar_cash", None, 1800, 0, 6000, "credits", "cash gate for radar under the airfield opening");
    (EconomyAirDefenseFrame, "economy.air_defense_frame", None, 0, 0, 100000, "frames", "frame after which a base anti-air emplacement is built even before air is sighted");
    (EconomyAirDefenseCash, "economy.air_defense_cash", None, 800, 0, 6000, "credits", "cash gate for a base anti-air emplacement");
    (EconomyMinerCashGate, "economy.miner_cash_gate", None, 0, 0, 6000, "credits", "cash gate for replacing a missing worker");
    (EconomyIndustryRefineryCash, "economy.industry_refinery_cash", None, 1800, 0, 6000, "credits", "cash gate for refinery under the industry opening");
    (EconomyRefineryGainMin, "economy.refinery_gain_min", None, 800, 0, 5000, "credits", "minimum extension income gain for another refinery");
    (EconomyRefineryExpandCash, "economy.refinery_expand_cash", None, 3400, 0, 6000, "credits", "cash gate for a refinery justified by extension gain");
    (EconomyRefineryExpandMiners, "economy.refinery_expand_miners", None, 9, 0, 12, "count", "worker count below which the extension-gain refinery is bought");
    (EconomyRefineryExpandTanks, "economy.refinery_expand_tanks", None, 8, 0, 12, "count", "tanks required before an extension-gain refinery");
    (EconomyRefineryMaxRefs, "economy.refinery_max_refs", None, 6, 1, 12, "count", "refinery count below which expansion still adds one");
    (EconomyRadarCashGate, "economy.radar_cash_gate", None, 900, 0, 6000, "credits", "cash gate for a first radar");
    (EconomyRadarTanks, "economy.radar_tanks", None, 2, 0, 12, "count", "tanks that justify a radar without pressure");
    (EconomyRadarPressureTanks, "economy.radar_pressure_tanks", None, 4, 0, 12, "count", "tanks that justify a radar under pressure");
    (EconomyLabCashGate, "economy.lab_cash_gate", None, 1800, 0, 6000, "credits", "cash gate for a first lab");
    (EconomyLabMiners, "economy.lab_miners", None, 2, 0, 12, "count", "workers required for the standard lab cash gate");
    (EconomyLabTanks, "economy.lab_tanks", None, 3, 0, 12, "count", "tanks required for the standard lab cash gate");
    (EconomyLabShiftCash, "economy.lab_shift_cash", None, 1450, 0, 6000, "credits", "cash gate for a lab when the counter needs to change");
    (EconomyLabShiftTanks, "economy.lab_shift_tanks", None, 2, 0, 12, "count", "tanks required for a counter-shift lab");
    (EconomyLabSuperTanks, "economy.lab_super_tanks", None, 2, 0, 12, "count", "tanks required to pair superweapons with a lab");
    (EconomyLabSuperCash, "economy.lab_super_cash", None, 2500, 0, 6000, "credits", "cash gate for a superweapon lab");
    (EconomyExpandCashGate, "economy.expand_cash_gate", None, 900, 0, 6000, "credits", "cash gate for another factory line or expansion");
    (EconomySecondFactoryTanks, "economy.second_factory_tanks", None, 4, 0, 12, "count", "tanks required before a second factory line");
    (EconomyExpandMiners, "economy.expand_miners", None, 2, 0, 12, "count", "workers required before expanding production");
    (EconomyExpandTanks, "economy.expand_tanks", None, 2, 0, 12, "count", "tanks required before expanding production");
    (EconomyTankUtilityScaleBps, "economy.tank_utility_scale_bps", None, 14000, 0, 100000, "bps", "scale on the square-law tank utility");
    (EconomyTankSpawnerUtility, "economy.tank_spawner_utility", None, 900, 0, 10000, "score", "utility of a spawner or controller vehicle without offense");
    (EconomyTankFallbackUtility, "economy.tank_fallback_utility", None, 400, 0, 10000, "score", "utility of an unarmed vehicle without offense");
    (EconomyTankSpeedOffset, "economy.tank_speed_offset", None, 8, 0, 40, "speed", "speed offset in the tank selection factor");
    (EconomyTankCounterDivisor, "economy.tank_counter_divisor", None, 4, 1, 20, "divisor", "divisor on the Lanchester counter score");
    (EconomyNormalV3Count, "economy.normal_v3_count", None, 0, 0, 12, "count", "siege rocket vehicles kept under normal conditions");
    (EconomySiegeV3Count, "economy.siege_v3_count", None, 0, 0, 12, "count", "siege rocket vehicles kept when enemy defenses require standoff fire");
    (EconomyV3CashGate, "economy.v3_cash_gate", None, 0, 0, 6000, "credits", "cash gate for producing a siege rocket vehicle");
    (EconomyAaAirTankDivisor, "economy.aa_air_tank_divisor", None, 5, 1, 20, "divisor", "tank divisor for anti-air under enemy air");
    (EconomyAaTankThreshold, "economy.aa_tank_threshold", None, 5, 0, 12, "count", "tank count that starts generic anti-air production");
    (EconomyAaTankDivisor, "economy.aa_tank_divisor", None, 6, 1, 20, "divisor", "tank divisor for generic anti-air production");
    (CampaignOpeningPressureDistance, "campaign.opening_pressure_distance", None, 3600, 0, 20000, "dist2", "pressure-style distance to the enemy start for an infiltration opening");
    (CampaignOpeningOilRadius, "campaign.opening_oil_radius", None, 900, 0, 20000, "dist2", "squared radius for counting nearby oil sites in the opening");
    (CampaignOpeningFranceStrongpointDistance, "campaign.opening_france_strongpoint_distance", None, 2500, 0, 20000, "dist2", "France distance below which the opening is a strongpoint");
    (CampaignOpeningKoreaAirfieldDistance, "campaign.opening_korea_airfield_distance", None, 1600, 0, 20000, "dist2", "Korea distance at or beyond which the opening is an airfield");
    (CampaignOpeningCloseInfiltrationDistance, "campaign.opening_close_infiltration_distance", None, 2100, 0, 20000, "dist2", "distance below which a close infiltration opening is chosen");
    (CampaignOpeningFarIndustryDistance, "campaign.opening_far_industry_distance", None, 5184, 0, 20000, "dist2", "distance at or beyond which a distant industry opening is chosen");
    (BeliefWeightLab, "belief.weight_lab", None, 800, 0, 5000, "score", "log-likelihood weight per observed lab");
    (BeliefWeightSuper, "belief.weight_super", None, 800, 0, 5000, "score", "log-likelihood weight per observed superweapon");
    (BeliefWeightTechValue, "belief.weight_tech_value", None, 400, 0, 5000, "score", "log-likelihood weight for scouted tech spend");
    (BeliefWeightBoom, "belief.weight_boom", None, 640, 0, 5000, "score", "log-likelihood weight for worker boom evidence");
    (BeliefWeightMass, "belief.weight_mass", None, 560, 0, 5000, "score", "log-likelihood weight for mass army evidence");
    (BeliefWeightRush, "belief.weight_rush", None, 800, 0, 5000, "score", "log-likelihood weight for early rush evidence");
    (BeliefWeightTechAbsent, "belief.weight_tech_absent", None, 320, 0, 5000, "score", "log-likelihood penalty for missing tech evidence");
    (BeliefWeightBoomAbsent, "belief.weight_boom_absent", None, 280, 0, 5000, "score", "log-likelihood penalty for missing boom evidence");
    (BeliefWeightRushAbsent, "belief.weight_rush_absent", None, 360, 0, 5000, "score", "log-likelihood penalty for missing rush evidence");
    (BeliefWeightMassAbsent, "belief.weight_mass_absent", None, 200, 0, 5000, "score", "log-likelihood penalty for missing mass evidence");
    (BeliefWeightRushConflict, "belief.weight_rush_conflict", None, 560, 0, 5000, "score", "log-likelihood penalty for a rush conflicting with boom");
    (BeliefTechValueThreshold, "belief.tech_value_threshold", None, 1500, 0, 20000, "value", "observed tech spend that counts as tech evidence");
    (BeliefBoomWorkers, "belief.boom_workers", None, 3, 0, 32, "count", "observed workers that count as boom evidence");
    (BeliefRushFrame, "belief.rush_frame", None, 7200, 0, 100000, "frames", "last frame for crediting early rush pressure");
    (BeliefRushPressure, "belief.rush_pressure", None, 700, 0, 10000, "value", "observed pressure that counts as an early rush");
    (BeliefRushField, "belief.rush_field", None, 1800, 0, 10000, "value", "early visible enemy field value that counts as rush evidence");
    (BeliefRushFoot, "belief.rush_foot", None, 6, 0, 32, "count", "early visible enemy infantry count that counts as rush evidence");
    (EconomyRushFootBase, "economy.rush_foot_base", None, 4, 0, 24, "count", "base infantry target when an enemy rush is predicted");
    (EconomyRushFootEnemyDiv, "economy.rush_foot_enemy_div", None, 2, 1, 8, "divisor", "divisor on visible enemy infantry added to the rush response target");
    (FrontsRushScouts, "fronts.rush_scouts", Some("fronts"), 2, 1, 4, "count", "scout demand while an enemy rush is predicted and the enemy base is unseen");
    (FrontsRushDefense, "fronts.rush_defense", Some("fronts"), 1, 0, 1, "flag", "concentrate mobile combat units on the home defense line while an enemy rush is predicted");
    (FrontsRushDefenseRadius, "fronts.rush_defense_radius", Some("fronts"), 40, 8, 128, "cells", "enemy distance from home or own buildings that triggers rush defense");
    (NavigationHighGroundCost, "navigation.high_ground_cost", None, 3, 0, 32, "score", "extra route cost per four height levels below the map's highest ground");
    (FormationHighGroundWeight, "formation.high_ground_weight", Some("formation"), 32, 0, 128, "score", "post-selection score per raw terrain height level above the threat");
    (BeliefDefaultIncome900, "belief.default_income900", None, 700, 0, 10000, "credits", "unscouted baseline income per 900 frames");
    (BeliefDefaultProductionEarly900, "belief.default_production_early900", None, 900, 0, 20000, "credits", "unscouted production per 900 frames before the split frame");
    (BeliefDefaultProductionLate900, "belief.default_production_late900", None, 1400, 0, 20000, "credits", "unscouted production per 900 frames after the split frame");
    (BeliefProductionSplitFrame, "belief.production_split_frame", None, 1800, 0, 100000, "frames", "frame after which the higher default production is assumed");
    (BeliefCoverageDarkPct, "belief.coverage_dark_pct", None, 70, 0, 100, "pct", "unobserved share of the dark budget under full scout coverage");
    (NavalReserve, "naval.reserve", Some("specials"), 1100, 0, 6000, "credits", "cash floor before naval or air requests");
    (AirRaidAaTolerance, "air.raid_aa_tolerance", None, 8, 0, 32, "count", "anti-air sites along a strike path that healthy heavy air accepts");
    (BreachFollowRadius, "breach.follow_radius", None, 24, 0, 64, "cells", "enemy structure radius whose value a destroyed defense unlocks");
    (TradeMinHoldFrames, "trade.min_hold_frames", None, 240, 0, 20000, "frames", "minimum frames an active base-trade proposal is held before switching or exiting");
    (TradeExitConfirmFrames, "trade.exit_confirm_frames", None, 64, 0, 20000, "frames", "frames an inactive base-trade result must persist before releasing a held proposal");
    (TradeArrivalWindow, "trade.arrival_window_frames", None, 600, 60, 3000, "frames", "arrival window for base-trade attackers and predicted home threats");
    (OperationsGuardHoldFrames, "operations.guard_hold_frames", None, 240, 0, 20000, "frames", "minimum frames a reduced home guard quota is held before shrinking");
    (OperationsEscortHoldFrames, "operations.escort_hold_frames", None, 240, 0, 20000, "frames", "minimum frames a reduced escort quota is held before shrinking");
    (OperationsReadyStreak, "operations.ready_streak", None, 2, 1, 30, "count", "consecutive decisions at the gate required to latch ready");
    (OperationsReadyReleasePct, "operations.ready_release_pct", None, 85, 50, 100, "pct", "share of the gate below which a latched ready assault is released");
    (OperationsGateMax, "operations.gate_max", None, 128, 1, 512, "count", "upper bound on the final scaled assault unit gate");
    (TimingLatestDeparturePct, "timing.latest_departure_pct", None, 70, 50, 100, "pct", "gate share accepted once a timing window reaches its latest departure frame");
    (OperationsWeaknessBase, "operations.weakness_base", None, 2200, 0, 10000, "score", "base regional weakness opportunity value in operation target scoring");
    (OperationsWeaknessDecay, "operations.weakness_decay_frames", None, 960, 60, 10000, "frames", "decay horizon for last-observed mobile units in the regional weakness map");
    (OperationsWeaknessRadius, "operations.weakness_radius", None, 16, 4, 64, "cells", "radius around a target used by the regional weakness map");
    (OperationsAlternativeMarginPct, "operations.alternative_margin_pct", None, 450, 100, 1000, "pct", "score margin an alternative target needs over an affordable capital");
    (EmergencyEngineerReserve, "emergency.engineer_reserve", Some("emergency"), 1000, 0, 6000, "credits", "cash floor before emergency engineer training");
    (CampaignPushOffset, "campaign.push_offset", None, 0, -3, 6, "count", "offset on the style push target before clamping");
    (CampaignContainPressure, "campaign.contain_pressure", None, 0, 0, 10000, "value", "local enemy value that triggers containment when a base building is damaged");
    (FrontsPushMin, "fronts.push_min", Some("fronts"), 2, 1, 12, "count", "lower clamp on the column target");
    (FrontsPushMax, "fronts.push_max", Some("fronts"), 6, 1, 12, "count", "upper clamp on the column target");
    (FrontsPushRichMin, "fronts.push_rich_min", Some("fronts"), 4, 1, 12, "count", "lower clamp on the rich column target");
    (FrontsPushRichMax, "fronts.push_rich_max", Some("fronts"), 7, 1, 12, "count", "upper clamp on the rich column target");
    (CampaignRaidSharePct, "campaign.raid_share_pct", None, 25, 0, 50, "pct", "share of the core released to raids");
    (CampaignRaidShareControlPct, "campaign.raid_share_control_pct", None, 35, 0, 50, "pct", "raid share under the control style");
    (OperationsCautionPct, "operations.caution_pct", None, 0, 0, 200, "pct", "caution scaling on the siege requirement");
    (OperationsRequirementPct, "operations.requirement_pct", None, 100, 25, 200, "pct", "scaling of the final siege unit requirement");
    (OperationsAssaultWindowFrame, "operations.assault_window_frame", None, 16000, 0, 100000, "frames", "frame after which the late assault requirement applies");
    (OperationsLateRequirementPct, "operations.late_requirement_pct", None, 100, 25, 200, "pct", "scaling of the siege unit requirement after the assault window");
    (OperationsMinimumUnits, "operations.minimum_units", None, 0, 0, 128, "count", "minimum field force before an assault can launch");
    (OperationsStickyAssaultUnits, "operations.sticky_assault_units", None, 6, 0, 64, "count", "available force that authorizes assault even when the defensive estimate rises");
    (OperationsStickyAcceptedMin, "operations.sticky_accepted_min", None, 0, 0, 64, "count", "available force needed to keep an accepted assault authorized");
    (OperationsRepulseLossPct, "operations.repulse_loss_pct", None, 90, 25, 100, "pct", "share of the committed column lost before declaring a repulse");
    (OperationsHomeReservePct, "operations.home_reserve_pct", None, 0, 0, 100, "pct", "share of the field army held as a home reserve against counterattacks");
    (FrontsTargetSwitchFrames, "fronts.target_switch_frames", Some("fronts"), 384, 0, 5000, "frames", "minimum age of an advancing formation target before a better one may replace it");
    (FrontsTargetSwitchGainPct, "fronts.target_switch_gain_pct", Some("fronts"), 130, 100, 300, "pct", "score advantage a new formation target needs over the sticky target");
    (FrontsTargetHpFloor, "fronts.target_hp_floor", Some("fronts"), 25, 1, 100, "pct", "remaining-health floor in formation target fragility scoring");
    (FrontsTargetTableWeightPct, "fronts.target_table_weight_pct", Some("fronts"), 12, 0, 100, "pct", "knowledge-table weight added to the live target priority");
    (FrontsTargetDistanceWeight, "fronts.target_distance_weight", Some("fronts"), 12, 0, 200, "score", "score penalty per cell to a formation target");
    (FrontsTargetFocusBonus, "fronts.target_focus_bonus", Some("fronts"), 15000, 0, 100000, "score", "combat score bonus for the formation's chosen building");
    (FrontsDefenseMarginCells, "fronts.defense_margin_cells", Some("fronts"), 3, 0, 12, "cells", "extra range around a target counted as defensive coverage");
    (FrontsDefensePenaltyPct, "fronts.defense_penalty_pct", Some("fronts"), 100, 0, 300, "pct", "defense coverage weight in formation target scoring");
    (FrontsDefenseBypassPct, "fronts.defense_bypass_pct", Some("fronts"), 80, 0, 200, "pct", "defense coverage share of formation power that counts as bypassable");
    (FrontsDefenseChargePct, "fronts.defense_charge_pct", Some("fronts"), 140, 0, 300, "pct", "formation power share of defense coverage required to charge");
    (FrontsHardTradePct, "fronts.hard_trade_pct", Some("fronts"), 100, 0, 200, "pct", "target value share of formation value that disables retreat");
    (FrontsAssaultHomeGuards, "fronts.assault_home_guards", Some("fronts"), 0, 0, 64, "count", "home hub guards retained while the main assault is active");
    (FrontsAssaultIntercepts, "fronts.assault_intercepts", Some("fronts"), 0, 0, 1, "flag", "allow distant local intercepts to peel units from the main assault");
    (FrontsChokeRadius, "fronts.choke_radius", Some("fronts"), 22, 8, 64, "cells", "distance from the enemy objective for fixed blocking chokepoints");
    (FrontsChokeMax, "fronts.choke_max", Some("fronts"), 2, 1, 8, "count", "maximum fixed blocking chokepoints in front of the enemy objective");
    (FrontsChokepoint, "fronts.chokepoint", Some("fronts"), 1, 0, 1, "flag", "concentrate spare units at fixed blocking chokepoints ahead of the assault");
    (SquadsClearAssaultAlarms, "squads.clear_assault_alarms", None, 1, 0, 1, "flag", "clear temporary local alarms while the main assault is active");
    (FrontsGateRiskPct, "fronts.gate_risk_pct", Some("fronts"), 1, 0, 200, "pct", "safety margin percentage added to front wave risk");
    (FrontsWaveGatePct, "fronts.wave_gate_pct", Some("fronts"), 100, 1, 200, "pct", "scaling of the requirement cost used as the expedition wave gate");
    (FrontsLaunchUnits, "fronts.launch_units", Some("fronts"), 6, 1, 64, "count", "free tank-equivalent power needed to start a new advance wave");
    (FrontsLaunchFrame, "fronts.launch_frame", Some("fronts"), 16000, 0, 100000, "frames", "earliest frame at which a new advance wave may launch");
    (FrontsRetryGrowthPct, "fronts.retry_growth_pct", Some("fronts"), 35, 0, 100, "pct", "increase in launch threshold after each repelled wave");
    (FrontsFollowCells, "fronts.follow_cells", Some("fronts"), 512, 0, 512, "cells", "maximum distance behind the leading column for follow-up units");
    (FrontsSustainUnits, "fronts.sustain_units", Some("fronts"), 2, 1, 64, "count", "remaining free force that keeps an advancing wave moving");
    (FrontsPaceCells, "fronts.pace_cells", Some("fronts"), 48, 0, 128, "cells", "front cluster depth for pacing faster vehicles with the slowest front unit");
    (SquadsClearAlarmsAdvancing, "squads.clear_alarms_advancing", None, 1, 0, 1, "flag", "clear temporary local alarm responses while the campaign is advancing");
    (CombatAdvanceBuildingBonus, "combat.advance_building_bonus", None, 0, 0, 10000, "score", "combat score bonus for structures attacked by advancing units");
    (RelayMaxDistanceCells, "relay.max_distance_cells", None, 128, 16, 512, "cells", "maximum base distance for an early engineer capture ride");
    (RelayRideMaxFrames, "relay.ride_max_frames", None, 7200, 160, 20000, "frames", "maximum engine time allowed for an engineer capture ride");
    (RelayRidePickupFrames, "relay.ride_pickup_frames", None, 1200, 160, 5000, "frames", "maximum time to board an engineer into a carrier");
    (RelayRideWithAssault, "relay.ride_with_assault", None, 1, 0, 1, "flag", "wait for the main assault to distract base defenses before an engineer ride");
    (RelayRideWindowFrames, "relay.ride_window_frames", None, 24000, 1000, 50000, "frames", "last frame at which an engineer ride may be launched");
    (RelayEngineerRush, "relay.engineer_rush", None, 1, 0, 1, "flag", "let an unloaded engineer approach a defended capture target");
    (RelayStageCells, "relay.stage_cells", None, 50, 10, 120, "cells", "distance from the capture target where a ride may wait for the army");
    (RelayStageActivateCells, "relay.stage_activate_cells", None, 32, 10, 80, "cells", "friendly distance to the target that releases a staged engineer ride");
    (EngineerRaidFrame, "engineer.raid_frame", None, 0, 0, 100000, "frames", "frame after which extra engineers may walk toward the enemy base");
    (EngineerRaidCount, "engineer.raid_count", None, 0, 0, 6, "count", "engineer count desired for a late walking capture raid");
    (EngineerRaidStageCells, "engineer.raid_stage_cells", None, 16, 4, 64, "cells", "distance from the target where a walking raid waits for the army");
    (EngineerRaidActivateCells, "engineer.raid_activate_cells", None, 28, 8, 80, "cells", "friendly combat distance to the target that releases a walking raid");
    (FieldRaceMinShareBps, "field_race.min_share_bps", None, 1500, 0, 10000, "bps", "minimum ore value share of the map for a field-race candidate");
    (FieldRaceMinValue, "field_race.min_value", None, 12000, 0, 100000, "credits", "minimum remaining ore value for a field-race candidate");
    (FieldRaceMaxEta, "field_race.max_eta", None, 4200, 0, 20000, "frames", "maximum projected travel time to pull the base to an ore field");
    (FieldRaceMaxEscort, "field_race.max_escort", None, 4, 0, 32, "count", "maximum escort vehicles for a field-race move");
    (TimingGateDiscountCapPct, "timing.gate_discount_cap_pct", None, 30, 0, 30, "pct", "cap on the timing window gate discount");
    (ReactionsCvarRiskPct, "reactions.cvar_risk_pct", Some("reaction-evpi"), 40, 0, 100, "pct", "CVaR tail penalty weight");
    (DirectorAggressionPct, "director.aggression_pct", Some("macro-director"), 100, 50, 150, "pct", "scales available force and target value for the director");
    (InterceptMissileLayers, "intercept.missile_layers", Some("missile-defense"), 2, 1, 4, "count", "interceptor layers per missile signal");
    (PostureRadReturnPct, "posture.rad_return_pct", Some("field-exposure"), 15, 5, 60, "pct", "expected radiation damage share of the desolator price");
    (KitingSpeedMarginPct, "kiting.speed_margin_pct", Some("kiting"), 1, 1, 50, "pct", "minimum speed advantage to kite");
    (KitingRangeMarginPct, "kiting.range_margin_pct", Some("kiting"), 1, 1, 50, "pct", "minimum range advantage to kite");
    (ArmorLinePackCount, "armor_line.pack_count", Some("armor-line"), 4, 3, 8, "count", "minimum visible pack size to answer");
    (ArmorLinePackRadius, "armor_line.pack_radius", Some("armor-line"), 4, 2, 7, "cells", "counting radius around an enemy vehicle");
    (ArmorLineSupportRadius, "armor_line.support_radius", Some("armor-line"), 22, 8, 32, "cells", "muster radius of the answering line");
    (DirectorAttackOddsPivotBps, "director.attack_odds_pivot_bps", Some("macro-director"), 5000, 0, 10000, "bps", "win probability pivot for the attack score");
    (DirectorAttackOddsN60, "director.attack_odds_n60", Some("macro-director"), 30, 0, 240, "n60", "weight on the win probability delta");
    (DirectorAttackTargetN60, "director.attack_target_n60", Some("macro-director"), 10, 0, 240, "n60", "weight on the attack target value");
    (DirectorAttackTargetCap, "director.attack_target_cap", Some("macro-director"), 3000, 0, 9000, "score", "cap on the attack target term");
    (DirectorAttackUrgencyN60, "director.attack_urgency_n60", Some("macro-director"), 15, 0, 240, "n60", "weight on timing urgency for attack");
    (DirectorAttackWaitCostN60, "director.attack_wait_cost_n60", Some("macro-director"), 30, 0, 240, "n60", "weight on the wait cost for attack");
    (DirectorAttackHomeGapN60, "director.attack_home_gap_n60", Some("macro-director"), 120, 0, 240, "n60", "weight on the home defense gap for attack");
    (DirectorHarassMinForce, "director.harass_min_force", Some("macro-director"), 1000, 0, 3000, "value", "minimum field value to consider harass");
    (DirectorHarassBase, "director.harass_base", Some("macro-director"), 900, 0, 2700, "score", "base harass score");
    (DirectorHarassEcoN60, "director.harass_eco_n60", Some("macro-director"), 30, 0, 240, "n60", "weight on enemy growth for harass");
    (DirectorHarassAntiBoomN60, "director.harass_anti_boom_n60", Some("macro-director"), 10, 0, 240, "n60", "weight on inferred expansion for harass");
    (DirectorHarassHomeGapN60, "director.harass_home_gap_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the home gap for harass");
    (DirectorExpandGainN60, "director.expand_gain_n60", Some("macro-director"), 90, 0, 240, "n60", "weight on expansion income gain");
    (DirectorExpandCostN60, "director.expand_cost_n60", Some("macro-director"), 20, 0, 240, "n60", "weight on expansion cost");
    (DirectorExpandUrgencyN60, "director.expand_urgency_n60", Some("macro-director"), 12, 0, 240, "n60", "weight on urgency against expanding");
    (DirectorExpandHomeGapN60, "director.expand_home_gap_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the home gap against expanding");
    (DirectorDevelopDeficitBonus, "director.develop_deficit_bonus", Some("macro-director"), 2400, 0, 7200, "score", "develop bonus when a defense deficit exists");
    (DirectorDevelopBaseBonus, "director.develop_base_bonus", Some("macro-director"), 600, 0, 1800, "score", "develop bonus without a deficit");
    (DirectorDevelopGainN60, "director.develop_gain_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the tech counter gain");
    (DirectorDevelopCostN60, "director.develop_cost_n60", Some("macro-director"), 20, 0, 240, "n60", "weight on the tech cost");
    (DirectorDevelopRushN60, "director.develop_rush_n60", Some("macro-director"), 10, 0, 240, "n60", "weight on inferred aggression against developing");
    (DirectorDevelopHomeGapN60, "director.develop_home_gap_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the home gap against developing");
    (DirectorDefendGapBase, "director.defend_gap_base", Some("macro-director"), 2500, 0, 7500, "score", "defend base score while a home gap exists");
    (DirectorDefendGapN60, "director.defend_gap_n60", Some("macro-director"), 180, 0, 360, "n60", "weight on the home gap for defend");
    (DirectorDefendThreatBase, "director.defend_threat_base", Some("macro-director"), 800, 0, 2400, "score", "defend base score under threat without a gap");
    (DirectorDefendThreatN60, "director.defend_threat_n60", Some("macro-director"), 30, 0, 240, "n60", "weight on home threat for defend");
    (DirectorDefendIdle, "director.defend_idle", Some("macro-director"), -1500, -4500, 0, "score", "defend score with no home threat");
    (DirectorWaitGrowthBonus, "director.wait_growth_bonus", Some("macro-director"), 900, 0, 2700, "score", "wait bonus while growth is nonnegative");
    (DirectorWaitDeclineN60, "director.wait_decline_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on declining growth while waiting");
    (DirectorWaitCostN60, "director.wait_cost_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the wait cost");
    (DirectorWaitUrgencyN60, "director.wait_urgency_n60", Some("macro-director"), 20, 0, 240, "n60", "weight on urgency against waiting");
    (DirectorWaitLossBonus, "director.wait_loss_bonus", Some("macro-director"), 1200, 0, 3600, "score", "wait bonus on a predicted loss without a home gap");
    (DirectorTradeMinForce, "director.trade_min_force", Some("macro-director"), 2500, 0, 7500, "value", "minimum field value to consider a base trade");
    (DirectorTradeMinOddsBps, "director.trade_min_odds_bps", Some("macro-director"), 5500, 0, 10000, "bps", "minimum win probability for a base trade");
    (DirectorTradeBase, "director.trade_base", Some("macro-director"), 1800, 0, 5400, "score", "base trade score");
    (DirectorTradeTargetN60, "director.trade_target_n60", Some("macro-director"), 12, 0, 240, "n60", "weight on the trade target value");
    (DirectorTradeTargetCap, "director.trade_target_cap", Some("macro-director"), 3500, 0, 10500, "score", "cap on the trade target term");
    (DirectorTradeHomeGapN60, "director.trade_home_gap_n60", Some("macro-director"), 60, 0, 240, "n60", "weight on the home gap for a trade");
    (DirectorTradeThreatN60, "director.trade_threat_n60", Some("macro-director"), 20, 0, 240, "n60", "weight on home threat against a trade");
    (DirectorTradeIdle, "director.trade_idle", Some("macro-director"), -10000, -30000, 0, "score", "trade score when odds are too low");
    (DirectorPivotAaGap, "director.pivot_aa_gap", Some("macro-director"), 400, 0, 1200, "value", "anti-air deficit that pivots to anti-air tech");
    (DirectorPivotTechBps, "director.pivot_tech_bps", Some("macro-director"), 7000, 0, 10000, "bps", "inferred enemy tech that forces the anti-air pivot");
    (DirectorPivotSiegeGap, "director.pivot_siege_gap", Some("macro-director"), 600, 0, 1800, "value", "siege deficit that pivots to siege tech");
    (DirectorPivotArmorAggressionBps, "director.pivot_armor_aggression_bps", Some("macro-director"), 6500, 0, 10000, "bps", "inferred aggression that pivots to heavy armor");
    (DirectorGateUrgentThresholdBps, "director.gate_urgent_threshold_bps", Some("macro-director"), 0, 0, 10000, "bps", "urgency that lowers the muster gate");
    (DirectorGateUrgentBps, "director.gate_urgent_bps", Some("macro-director"), 7200, 7200, 12000, "bps", "muster gate under high urgency");
    (DirectorGatePressingThresholdBps, "director.gate_pressing_threshold_bps", Some("macro-director"), 4500, 0, 10000, "bps", "urgency that slightly lowers the muster gate");
    (DirectorGatePressingBps, "director.gate_pressing_bps", Some("macro-director"), 8800, 7200, 12000, "bps", "muster gate under moderate urgency");
    (DirectorGateCautiousGrowth, "director.gate_cautious_growth", Some("macro-director"), 300, -1000, 1000, "growth", "growth plus a predicted loss that raises the muster gate");
    (DirectorGateCautiousBps, "director.gate_cautious_bps", Some("macro-director"), 11200, 7200, 12000, "bps", "muster gate while growing despite a predicted loss");
    (CrushCrowdMin, "crush.crowd_min", Some("micro"), 4, 2, 12, "count", "minimum nearby enemy infantry before multiple crushers are admitted");
    (CrushOverloadPct, "crush.overload_pct", Some("micro"), 200, 100, 600, "pct", "enemy infantry health relative to one firing interval that counts as swamped");
    (CrushCrowdRadius, "crush.crowd_radius", Some("micro"), 12, 4, 24, "cells", "search radius for nearby crushable infantry density");
    (CrushReachCells, "crush.reach_cells", Some("micro"), 10, 1, 20, "cells", "maximum visible distance for a direct crossing candidate");
    (CrushMinHp, "crush.min_hp", Some("micro"), 55, 0, 100, "pct", "minimum health before issuing a crush move");
    (SpecialAirstrikeRange, "specials.airstrike_range", Some("specials"), 18, 4, 40, "cells", "maximum distance for issuing the Boris airstrike targeting attack");
    (SpecialAirstrikeClearance, "specials.airstrike_clearance", Some("specials"), 4, 0, 12, "cells", "minimum friendly distance from an airstrike target");
    (SpecialAirstrikeCooldown, "specials.airstrike_cooldown", Some("specials"), 384, 0, 2000, "frames", "cooldown after an airstrike targeting attack");
    (SpecialDeployMargin, "specials.deploy_margin", Some("specials"), 1, 0, 6, "cells", "extra reach beyond the deployed weapon range");
    (SpecialDeployCooldown, "specials.deploy_cooldown", Some("specials"), 96, 0, 600, "frames", "cooldown between deploy toggles or deployed attacks");
    (SpecialChargeClearance, "specials.charge_clearance", Some("specials"), 5, 0, 16, "cells", "enemy-free radius before charging a friendly Tesla defense");
    (TechnologyPredictionHorizon, "technology.prediction_horizon", None, 5400, 0, 20000, "frames", "enemy high-tech completion horizon treated as urgent");
    (TechnologyThreatBeliefBps, "technology.threat_belief_bps", None, 6500, 0, 10000, "bps", "Bayesian tech-posture probability that marks enemy high tech urgent");
    (OperationsTechTargetBonus, "operations.tech_target_bonus", None, 4500, 0, 15000, "score", "objective bonus for an enemy laboratory or superweapon while high tech is predicted");
    (OperationsTechAssaultPct, "operations.tech_assault_pct", None, 85, 25, 150, "pct", "assault requirement scaling when the enemy high-tech target is present");
    (FrontsTechTargetBonus, "fronts.tech_target_bonus", Some("fronts"), 5000, 0, 20000, "score", "formation target bonus for an enemy laboratory or superweapon under tech threat");
    (EconomyFortifyFrame, "economy.fortify_frame", None, 3600, 0, 100000, "frames", "frame after which home-facing ground defenses are added");
    (EconomyFortifyCount, "economy.fortify_count", None, 2, 0, 16, "count", "target number of home-facing ground defenses");
    (EconomyFortifyCash, "economy.fortify_cash", None, 2400, 0, 6000, "credits", "minimum cash before adding a home-facing defense");
    (EconomyTeslaCrew, "economy.tesla_crew", None, 2, 0, 6, "count", "electric-assault infantry kept beside powered defenses");
    (SpecialChargeCooldown, "specials.charge_cooldown", Some("specials"), 64, 0, 600, "frames", "cooldown between recharge orders");
    (SpecialDrainRange, "specials.drain_range", Some("specials"), 16, 1, 32, "cells", "maximum approach distance for a drain weapon target");
    (SpecialDrainMargin, "specials.drain_margin", Some("specials"), 1, 0, 6, "cells", "extra reach beyond the drain weapon range");
    (SpecialDrainCooldown, "specials.drain_cooldown", Some("specials"), 128, 0, 1200, "frames", "cooldown between drain attack orders");
    (SpecialDisarmMargin, "specials.disarm_margin", Some("specials"), 1, 0, 6, "cells", "extra reach for a bomb disarm order");
    (SpecialDisarmCooldown, "specials.disarm_cooldown", Some("specials"), 48, 0, 600, "frames", "cooldown between bomb disarm orders");
    (SpecialSensorLead, "specials.sensor_lead", Some("specials"), 2, 0, 8, "cells", "margin inside the SensorsSight radius for ASW escort");
    (SpecialSensorCooldown, "specials.sensor_cooldown", Some("specials"), 96, 0, 600, "frames", "route refresh interval for sensor escort");
}

/// Pairs where the first parameter must not exceed the second.
pub const CONSTRAINTS: &[(P, P)] = &[
    (P::FrontsPushMin, P::FrontsPushMax),
    (P::FrontsPushRichMin, P::FrontsPushRichMax),
    (P::EconomyRepairHpNormal, P::EconomyRepairHpCritical),
    (P::EconomyRadarTanks, P::EconomyRadarPressureTanks),
];

const N: usize = SPECS.len();
const WORDS: usize = N.div_ceil(64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    values: [i32; N],
    explicit: [u64; WORDS],
}

impl Default for Params {
    fn default() -> Self {
        let mut values = [0; N];
        for (i, spec) in SPECS.iter().enumerate() {
            values[i] = spec.default;
        }
        Self {
            values,
            explicit: [0; WORDS],
        }
    }
}

fn bad(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s)
}

impl P {
    fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.spec().name
    }
}

impl Params {
    pub fn get(&self, p: P) -> i32 {
        self.values[p as usize]
    }
    pub fn set(&mut self, name: &str, value: i32) -> io::Result<()> {
        let Some(i) = SPECS.iter().position(|s| s.name == name) else {
            return Err(bad("unknown param"));
        };
        let spec = &SPECS[i];
        if !(spec.min..=spec.max).contains(&value) {
            return Err(bad("param out of range"));
        }
        if self.explicit[i / 64] & (1_u64 << (i % 64)) != 0 {
            return Err(bad("duplicate param"));
        }
        self.explicit[i / 64] |= 1_u64 << (i % 64);
        self.values[i] = value;
        Ok(())
    }
    pub fn validate(&self) -> io::Result<()> {
        for &(low, high) in CONSTRAINTS {
            if self.get(low) > self.get(high) {
                return Err(bad("param constraint violated"));
            }
        }
        Ok(())
    }
    /// Name/value pairs that were explicitly set via --tune or --params, in registry order.
    pub fn explicit(&self) -> impl Iterator<Item = (&'static str, i32)> + '_ {
        SPECS.iter().enumerate().filter_map(|(i, s)| {
            (self.explicit[i / 64] & (1_u64 << (i % 64)) != 0).then_some((s.name, self.values[i]))
        })
    }
    /// Fingerprint of the registry schema itself: modules, specs and constraints.
    pub fn registry_digest() -> String {
        let mut h = Sha256::new();
        for &module in MODULES {
            h.update(format!("module {module}\n"));
        }
        for s in SPECS {
            h.update(format!(
                "param {} {} {} {} {} {} {}\n",
                s.name,
                s.module.unwrap_or("-"),
                s.default,
                s.min,
                s.max,
                s.scale.tag(),
                s.unit
            ));
        }
        for &(a, b) in CONSTRAINTS {
            h.update(format!("constraint {} {}\n", a.name(), b.name()));
        }
        format!("{:x}", h.finalize())
    }
    /// Fingerprint of this configuration: schema plus every value.
    pub fn digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(Self::registry_digest());
        h.update(b"\n");
        for (i, s) in SPECS.iter().enumerate() {
            h.update(format!("{}={}\n", s.name, self.values[i]));
        }
        format!("{:x}", h.finalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_consistent() {
        let mut names = std::collections::BTreeSet::new();
        for s in SPECS {
            assert!(names.insert(s.name), "duplicate {}", s.name);
            assert!(
                s.min <= s.default && s.default <= s.max,
                "bounds {}",
                s.name
            );
            if let Some(m) = s.module {
                assert!(MODULES.contains(&m), "unknown module {m} for {}", s.name);
            }
        }
        let params = Params::default();
        for (i, s) in SPECS.iter().enumerate() {
            assert_eq!(params.values[i], s.default);
        }
        assert!(params.validate().is_ok());
        assert!(params.explicit().next().is_none());
        assert_eq!(Params::registry_digest().len(), 64);
        assert_eq!(params.digest().len(), 64);
    }

    #[test]
    fn set_rejects_unknown_out_of_range_and_duplicates() {
        let mut p = Params::default();
        assert!(p.set("no.such", 1).is_err());
        assert!(p.set("fronts.push_min", 0).is_err());
        assert!(p.set("fronts.push_min", 13).is_err());
        p.set("fronts.push_min", 5).unwrap();
        assert!(p.set("fronts.push_min", 5).is_err());
        p.set("fronts.push_max", 4).unwrap();
        assert_eq!(p.get(P::FrontsPushMin), 5);
        assert!(p.validate().is_err());
        let names: Vec<_> = p.explicit().collect();
        assert_eq!(names, [("fronts.push_min", 5), ("fronts.push_max", 4)]);
    }
}
