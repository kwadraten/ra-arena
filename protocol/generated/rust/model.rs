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
}
