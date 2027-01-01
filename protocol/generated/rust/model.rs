// Generated from protocol/types.toml by tools/protocol-codegen/generate.py. Do not edit.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotUnit {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "x")]
    pub x: i32,
    #[serde(rename = "y")]
    pub y: i32,
    #[serde(rename = "category", skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(rename = "health", skip_serializing_if = "Option::is_none")]
    pub health: Option<i32>,
    #[serde(rename = "mode", skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(rename = "capabilities", skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    #[serde(rename = "cargo", skip_serializing_if = "Option::is_none")]
    pub cargo: Option<i32>,
    #[serde(rename = "occupants", skip_serializing_if = "Option::is_none")]
    pub occupants: Option<i32>,
    #[serde(rename = "capacity", skip_serializing_if = "Option::is_none")]
    pub capacity: Option<i32>,
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(rename = "veterancy", skip_serializing_if = "Option::is_none")]
    pub veterancy: Option<i32>,
    #[serde(rename = "passengerSizeUsed", skip_serializing_if = "Option::is_none")]
    pub passenger_size_used: Option<i32>,
    #[serde(rename = "mission", skip_serializing_if = "Option::is_none")]
    pub mission: Option<String>,
    #[serde(rename = "moving", skip_serializing_if = "Option::is_none")]
    pub moving: Option<bool>,
    #[serde(rename = "destinationX", skip_serializing_if = "Option::is_none")]
    pub destination_x: Option<i32>,
    #[serde(rename = "destinationY", skip_serializing_if = "Option::is_none")]
    pub destination_y: Option<i32>,
    #[serde(rename = "ammo", skip_serializing_if = "Option::is_none")]
    pub ammo: Option<i32>,
    #[serde(rename = "maxAmmo", skip_serializing_if = "Option::is_none")]
    pub max_ammo: Option<i32>,
    #[serde(rename = "reloading", skip_serializing_if = "Option::is_none")]
    pub reloading: Option<bool>,
    #[serde(rename = "passengers", skip_serializing_if = "Option::is_none")]
    pub passengers: Option<Vec<String>>,
    #[serde(rename = "weaponReady", skip_serializing_if = "Option::is_none")]
    pub weapon_ready: Option<bool>,
    #[serde(rename = "target", skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(rename = "targetX", skip_serializing_if = "Option::is_none")]
    pub target_x: Option<i32>,
    #[serde(rename = "targetY", skip_serializing_if = "Option::is_none")]
    pub target_y: Option<i32>,
    #[serde(rename = "targetInRange", skip_serializing_if = "Option::is_none")]
    pub target_in_range: Option<bool>,
    #[serde(rename = "canFireAtTarget", skip_serializing_if = "Option::is_none")]
    pub can_fire_at_target: Option<bool>,
    #[serde(rename = "online", skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
    #[serde(rename = "underConstruction", skip_serializing_if = "Option::is_none")]
    pub under_construction: Option<bool>,
    #[serde(rename = "deployed", skip_serializing_if = "Option::is_none")]
    pub deployed: Option<bool>,
    #[serde(rename = "cloaked", skip_serializing_if = "Option::is_none")]
    pub cloaked: Option<bool>,
    #[serde(rename = "parasite", skip_serializing_if = "Option::is_none")]
    pub parasite: Option<bool>,
    #[serde(rename = "facing", skip_serializing_if = "Option::is_none")]
    pub facing: Option<i32>,
    #[serde(rename = "turretFacing", skip_serializing_if = "Option::is_none")]
    pub turret_facing: Option<i32>,
    #[serde(rename = "experience", skip_serializing_if = "Option::is_none")]
    pub experience: Option<i32>,
    #[serde(rename = "experienceBits", skip_serializing_if = "Option::is_none")]
    pub experience_bits: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Economy {
    #[serde(rename = "credits")]
    pub credits: i32,
    #[serde(rename = "powerOutput")]
    pub power_output: i32,
    #[serde(rename = "powerDrain")]
    pub power_drain: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TerrainCell {
    #[serde(rename = "x")]
    pub x: i32,
    #[serde(rename = "y")]
    pub y: i32,
    #[serde(rename = "kind")]
    pub kind: i32,
    #[serde(rename = "gems", skip_serializing_if = "Option::is_none")]
    pub gems: Option<bool>,
    #[serde(rename = "object", skip_serializing_if = "Option::is_none")]
    pub object_: Option<String>,
    #[serde(rename = "overlay", skip_serializing_if = "Option::is_none")]
    pub overlay: Option<String>,
    #[serde(rename = "height", skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    #[serde(rename = "bridgeDeck", skip_serializing_if = "Option::is_none")]
    pub bridge_deck: Option<i32>,
    #[serde(rename = "obstructed", skip_serializing_if = "Option::is_none")]
    pub obstructed: Option<bool>,
    #[serde(rename = "passable", skip_serializing_if = "Option::is_none")]
    pub passable: Option<i32>,
    #[serde(rename = "zones", skip_serializing_if = "Option::is_none")]
    pub zones: Option<Vec<i32>>,
    #[serde(rename = "ore", skip_serializing_if = "Option::is_none")]
    pub ore: Option<i32>,
    #[serde(rename = "siteFlags", skip_serializing_if = "Option::is_none")]
    pub site_flags: Option<i32>,
    #[serde(rename = "deckZone", skip_serializing_if = "Option::is_none")]
    pub deck_zone: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotAction {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "kind")]
    pub kind: String,
    #[serde(rename = "unit", skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(rename = "x", skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(rename = "y", skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(rename = "category", skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(rename = "target", skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Production {
    #[serde(rename = "category")]
    pub category: String,
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "progress")]
    pub progress: i32,
    #[serde(rename = "state")]
    pub state: String,
    #[serde(rename = "queued")]
    pub queued: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotSuperWeapon {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "target")]
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotPlayer {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "country", skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(rename = "human")]
    pub human: bool,
    #[serde(rename = "defeated")]
    pub defeated: bool,
    #[serde(rename = "own")]
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExploredRow {
    #[serde(rename = "y")]
    pub y: i32,
    #[serde(rename = "x")]
    pub x: i32,
    #[serde(rename = "cells")]
    pub cells: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotSuperWeaponTimer {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "state")]
    pub state: String,
    #[serde(rename = "framesRemaining")]
    pub frames_remaining: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MapInfo {
    #[serde(rename = "name")]
    pub name: String,
    #[serde(rename = "width")]
    pub width: i32,
    #[serde(rename = "height")]
    pub height: i32,
    #[serde(rename = "coordinates")]
    pub coordinates: String,
    #[serde(rename = "theater")]
    pub theater: String,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GameModeInfo {
    #[serde(rename = "domain")]
    pub domain: String,
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "modeClass")]
    pub mode_class: String,
    #[serde(rename = "originalRow", skip_serializing_if = "Option::is_none")]
    pub original_row: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GameOptions {
    #[serde(rename = "startingCredits")]
    pub starting_credits: i32,
    #[serde(rename = "unitCount")]
    pub unit_count: i32,
    #[serde(rename = "bases")]
    pub bases: bool,
    #[serde(rename = "techLevel")]
    pub tech_level: i32,
    #[serde(rename = "shortGame")]
    pub short_game: bool,
    #[serde(rename = "superWeapons")]
    pub super_weapons: bool,
    #[serde(rename = "mcvRedeploy")]
    pub mcv_redeploy: bool,
    #[serde(rename = "allyChangeAllowed")]
    pub ally_change_allowed: bool,
    #[serde(rename = "buildOffAlly")]
    pub build_off_ally: bool,
    #[serde(rename = "shroud")]
    pub shroud: bool,
    #[serde(rename = "fogOfWar")]
    pub fog_of_war: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PublicTypeRule {
    #[serde(rename = "code")]
    pub code: String,
    #[serde(rename = "access")]
    pub access: String,
    #[serde(rename = "price", skip_serializing_if = "Option::is_none")]
    pub price: Option<i32>,
    #[serde(rename = "buildFrames", skip_serializing_if = "Option::is_none")]
    pub build_frames: Option<i32>,
    #[serde(rename = "prerequisites", skip_serializing_if = "Option::is_none")]
    pub prerequisites: Option<Vec<String>>,
    #[serde(rename = "factories", skip_serializing_if = "Option::is_none")]
    pub factories: Option<Vec<String>>,
    #[serde(rename = "power", skip_serializing_if = "Option::is_none")]
    pub power: Option<i32>,
    #[serde(rename = "techLevel", skip_serializing_if = "Option::is_none")]
    pub tech_level: Option<i32>,
    #[serde(rename = "startingUnit", skip_serializing_if = "Option::is_none")]
    pub starting_unit: Option<bool>,
    #[serde(rename = "buildLimit", skip_serializing_if = "Option::is_none")]
    pub build_limit: Option<i32>,
    #[serde(rename = "capabilities", skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    #[serde(rename = "speed", skip_serializing_if = "Option::is_none")]
    pub speed: Option<i32>,
    #[serde(rename = "sight", skip_serializing_if = "Option::is_none")]
    pub sight: Option<i32>,
    #[serde(rename = "primaryDamage", skip_serializing_if = "Option::is_none")]
    pub primary_damage: Option<i32>,
    #[serde(rename = "primaryRange", skip_serializing_if = "Option::is_none")]
    pub primary_range: Option<i32>,
    #[serde(rename = "primaryRof", skip_serializing_if = "Option::is_none")]
    pub primary_rof: Option<i32>,
    #[serde(rename = "secondaryDamage", skip_serializing_if = "Option::is_none")]
    pub secondary_damage: Option<i32>,
    #[serde(rename = "secondaryRange", skip_serializing_if = "Option::is_none")]
    pub secondary_range: Option<i32>,
    #[serde(rename = "secondaryRof", skip_serializing_if = "Option::is_none")]
    pub secondary_rof: Option<i32>,
    #[serde(rename = "speedType", skip_serializing_if = "Option::is_none")]
    pub speed_type: Option<i32>,
    #[serde(rename = "movementZone", skip_serializing_if = "Option::is_none")]
    pub movement_zone: Option<i32>,
    #[serde(rename = "adjacent", skip_serializing_if = "Option::is_none")]
    pub adjacent: Option<i32>,
    #[serde(rename = "baseProvider", skip_serializing_if = "Option::is_none")]
    pub base_provider: Option<bool>,
    #[serde(rename = "foundation", skip_serializing_if = "Option::is_none")]
    pub foundation: Option<Vec<i32>>,
    #[serde(rename = "landCosts", skip_serializing_if = "Option::is_none")]
    pub land_costs: Option<Vec<i32>>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Objective {
    #[serde(rename = "id")]
    pub id: String,
    #[serde(rename = "kind")]
    pub kind: String,
    #[serde(rename = "stage")]
    pub stage: i32,
    #[serde(rename = "status")]
    pub status: String,
    #[serde(rename = "source")]
    pub source: String,
    #[serde(rename = "publicTarget", skip_serializing_if = "Option::is_none")]
    pub public_target: Option<String>,
    #[serde(rename = "deadlineFrame", skip_serializing_if = "Option::is_none")]
    pub deadline_frame: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MatchInfo {
    #[serde(rename = "revision")]
    pub revision: i32,
    #[serde(rename = "effectiveFrame")]
    pub effective_frame: i32,
    #[serde(rename = "map")]
    pub map: MapInfo,
    #[serde(rename = "mode")]
    pub mode: GameModeInfo,
    #[serde(rename = "competitorSeats")]
    pub competitor_seats: i32,
    #[serde(rename = "role")]
    pub role: String,
    #[serde(rename = "initialOptions")]
    pub initial_options: GameOptions,
    #[serde(rename = "currentOptions")]
    pub current_options: GameOptions,
    #[serde(rename = "rulesState")]
    pub rules_state: String,
    #[serde(rename = "typeRules")]
    pub type_rules: Vec<PublicTypeRule>,
    #[serde(rename = "objectiveState")]
    pub objective_state: String,
    #[serde(rename = "objectives")]
    pub objectives: Vec<Objective>,
    #[serde(rename = "stockPrerequisitesMet", skip_serializing_if = "Option::is_none")]
    pub stock_prerequisites_met: Option<Vec<String>>,
    #[serde(rename = "baseRevision", skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PublicTimer {
    #[serde(rename = "player")]
    pub player: String,
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "displaySecondsRemaining")]
    pub display_seconds_remaining: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VisibleProjectile {
    #[serde(rename = "x")]
    pub x: i32,
    #[serde(rename = "y")]
    pub y: i32,
    #[serde(rename = "z")]
    pub z: i32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OrderResult {
    #[serde(rename = "tick")]
    pub tick: i32,
    #[serde(rename = "index")]
    pub index: i32,
    #[serde(rename = "status")]
    pub status: String,
    #[serde(rename = "reason", skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(rename = "event", skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(rename = "eventReason", skip_serializing_if = "Option::is_none")]
    pub event_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlacementIndex {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "category")]
    pub category: String,
    #[serde(rename = "keys")]
    pub keys: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IdentityEvent {
    #[serde(rename = "kind")]
    pub kind: String,
    #[serde(rename = "frame")]
    pub frame: i32,
    #[serde(rename = "fromId", skip_serializing_if = "Option::is_none")]
    pub from_id: Option<String>,
    #[serde(rename = "toId", skip_serializing_if = "Option::is_none")]
    pub to_id: Option<String>,
    #[serde(rename = "cause", skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProductionJob {
    #[serde(rename = "jobId")]
    pub job_id: String,
    #[serde(rename = "category")]
    pub category: String,
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "startFrame")]
    pub start_frame: i32,
    #[serde(rename = "state")]
    pub state: String,
    #[serde(rename = "products")]
    pub products: Vec<String>,
    #[serde(rename = "tick", skip_serializing_if = "Option::is_none")]
    pub tick: Option<i32>,
    #[serde(rename = "index", skip_serializing_if = "Option::is_none")]
    pub index: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BotView {
    #[serde(rename = "tick")]
    pub tick: i32,
    #[serde(rename = "frame")]
    pub frame: i32,
    #[serde(rename = "rally")]
    pub rally: Vec<i32>,
    #[serde(rename = "units")]
    pub units: Vec<BotUnit>,
    #[serde(rename = "economy", skip_serializing_if = "Option::is_none")]
    pub economy: Option<Economy>,
    #[serde(rename = "buildings")]
    pub buildings: Vec<BotUnit>,
    #[serde(rename = "terrain")]
    pub terrain: Vec<TerrainCell>,
    #[serde(rename = "enemies")]
    pub enemies: Vec<BotUnit>,
    #[serde(rename = "actions")]
    pub actions: Vec<BotAction>,
    #[serde(rename = "production")]
    pub production: Vec<Production>,
    #[serde(rename = "neutralBuildings")]
    pub neutral_buildings: Vec<BotUnit>,
    #[serde(rename = "maxOrdersPerStep")]
    pub max_orders_per_step: i32,
    #[serde(rename = "superweapons", skip_serializing_if = "Option::is_none")]
    pub superweapons: Option<Vec<BotSuperWeapon>>,
    #[serde(rename = "players", skip_serializing_if = "Option::is_none")]
    pub players: Option<Vec<BotPlayer>>,
    #[serde(rename = "allies", skip_serializing_if = "Option::is_none")]
    pub allies: Option<Vec<BotUnit>>,
    #[serde(rename = "exploredTerrain", skip_serializing_if = "Option::is_none")]
    pub explored_terrain: Option<Vec<ExploredRow>>,
    #[serde(rename = "superweaponTimers", skip_serializing_if = "Option::is_none")]
    pub superweapon_timers: Option<Vec<BotSuperWeaponTimer>>,
    #[serde(rename = "matchInfo", skip_serializing_if = "Option::is_none")]
    pub match_info: Option<MatchInfo>,
    #[serde(rename = "enemySuperweaponTimers", skip_serializing_if = "Option::is_none")]
    pub enemy_superweapon_timers: Option<Vec<PublicTimer>>,
    #[serde(rename = "enemyProjectiles", skip_serializing_if = "Option::is_none")]
    pub enemy_projectiles: Option<Vec<VisibleProjectile>>,
    #[serde(rename = "orderResults", skip_serializing_if = "Option::is_none")]
    pub order_results: Option<Vec<OrderResult>>,
    #[serde(rename = "placeable", skip_serializing_if = "Option::is_none")]
    pub placeable: Option<Vec<PlacementIndex>>,
    #[serde(rename = "terrainStatus", skip_serializing_if = "Option::is_none")]
    pub terrain_status: Option<i32>,
    #[serde(rename = "obstacles", skip_serializing_if = "Option::is_none")]
    pub obstacles: Option<Vec<i32>>,
    #[serde(rename = "identityEvents", skip_serializing_if = "Option::is_none")]
    pub identity_events: Option<Vec<IdentityEvent>>,
    #[serde(rename = "productionJobs", skip_serializing_if = "Option::is_none")]
    pub production_jobs: Option<Vec<ProductionJob>>,
}

#[allow(dead_code)]
pub const DEFAULT_BOT_VIEW_MAX_ORDERS_PER_STEP: i32 = 1;