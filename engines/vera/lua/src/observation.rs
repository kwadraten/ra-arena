use std::borrow::Cow;

use serde::{Deserialize, Serialize};

pub fn parameter_shape(kind: &str) -> Option<&'static str> {
    match kind {
        "stop" | "scatter" | "guard" | "primary_factory" | "power_toggle" => Some("self"),
        "move" | "attack_move" | "guard_cell" | "set_rally" => Some("cell"),
        "move_target" | "attack_move_target" | "guard_target" | "enter" | "garrison"
        | "plant_c4" | "recycle" | "set_archive" => Some("object"),
        _ => None,
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuperWeaponDto {
    #[serde(rename = "type")]
    pub kind_type: String,
    pub target: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationDto {
    pub tick: i32,
    pub frame: i32,
    pub rally: Option<Vec<i32>>,
    pub units: Option<Vec<EntityDto>>,
    pub economy: Option<EconomyDto>,
    pub buildings: Option<Vec<EntityDto>>,
    pub terrain: Option<Vec<TerrainDto>>,
    pub production: Option<Vec<ProductionDto>>,
    pub enemies: Option<Vec<EntityDto>>,
    pub neutral_buildings: Option<Vec<EntityDto>>,
    pub actions: Option<Vec<ActionDto>>,
    #[serde(default = "default_max_orders")]
    pub max_orders_per_step: usize,
    pub superweapons: Option<Vec<SuperWeaponDto>>,
    pub players: Option<Vec<PlayerDto>>,
}

/// One playing house in the seat roster, the same scoreboard information the
/// stock client shows every human player: unique house name, country, whether
/// a human or the built-in AI drives it, and whether it has been defeated.
/// `own` marks the observing seat's own house.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerDto {
    pub name: String,
    pub country: Option<String>,
    pub human: bool,
    pub defeated: bool,
    pub own: bool,
}

fn default_max_orders() -> usize {
    1
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityDto {
    pub id: Option<String>,
    pub x: i32,
    pub y: i32,
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub unit_type: Option<String>,
    pub health: Option<i32>,
    pub mode: Option<String>,
    pub cargo: Option<i32>,
    pub occupants: Option<i32>,
    pub capacity: Option<i32>,
    pub capabilities: Option<Vec<String>>,
    /// Owning house name of a visible contact, matching `players[].name` —
    /// the same attribution a human reads from unit colors.
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EconomyDto {
    pub credits: i32,
    #[serde(default)]
    pub power_output: i32,
    #[serde(default)]
    pub power_drain: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainDto {
    pub x: i32,
    pub y: i32,
    pub kind: i32,
    pub gems: Option<bool>,
    pub object: Option<String>,
    pub overlay: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductionDto {
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub prod_type: Option<String>,
    #[serde(default)]
    pub progress: i32,
    pub state: Option<String>,
    #[serde(default)]
    pub queued: i32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionDto {
    pub id: Option<String>,
    pub kind: Option<String>,
    pub unit: Option<String>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    #[serde(rename = "type")]
    pub action_type: Option<String>,
    pub category: Option<String>,
    pub target: Option<String>,
}

/// Abstract observation surface shared by both the standalone JSON worker and
/// the embedded VERA host. `actions_all` and `actions_by_kind` allow lazy,
/// on-demand materialization of candidate actions.
pub trait ObservationSource {
    fn tick(&self) -> i32;
    fn frame(&self) -> i32;
    fn max_orders_per_step(&self) -> usize;
    fn rally(&self) -> Option<[i32; 2]>;
    fn economy(&self) -> Option<EconomyDto>;
    fn superweapons(&self) -> &[SuperWeaponDto];
    fn units(&self) -> &[EntityDto];
    fn buildings(&self) -> &[EntityDto];
    fn enemies(&self) -> &[EntityDto];
    fn neutral_buildings(&self) -> &[EntityDto];
    fn players(&self) -> &[PlayerDto];
    fn production(&self) -> &[ProductionDto];
    fn terrain(&self) -> &[TerrainDto];
    fn actions_all(&self) -> Cow<'_, [ActionDto]>;
    fn actions_by_kind(&self, kind: &str) -> Cow<'_, [ActionDto]>;
    fn is_allowed_action(&self, id: &str) -> bool;
}

impl ObservationSource for ObservationDto {
    fn tick(&self) -> i32 {
        self.tick
    }

    fn frame(&self) -> i32 {
        self.frame
    }

    fn max_orders_per_step(&self) -> usize {
        self.max_orders_per_step
    }

    fn rally(&self) -> Option<[i32; 2]> {
        self.rally
            .as_deref()
            .filter(|r| r.len() >= 2)
            .map(|r| [r[0], r[1]])
    }

    fn economy(&self) -> Option<EconomyDto> {
        self.economy
    }

    fn superweapons(&self) -> &[SuperWeaponDto] {
        self.superweapons.as_deref().unwrap_or(&[])
    }

    fn units(&self) -> &[EntityDto] {
        self.units.as_deref().unwrap_or(&[])
    }

    fn buildings(&self) -> &[EntityDto] {
        self.buildings.as_deref().unwrap_or(&[])
    }

    fn enemies(&self) -> &[EntityDto] {
        self.enemies.as_deref().unwrap_or(&[])
    }

    fn neutral_buildings(&self) -> &[EntityDto] {
        self.neutral_buildings.as_deref().unwrap_or(&[])
    }

    fn players(&self) -> &[PlayerDto] {
        self.players.as_deref().unwrap_or(&[])
    }

    fn production(&self) -> &[ProductionDto] {
        self.production.as_deref().unwrap_or(&[])
    }

    fn terrain(&self) -> &[TerrainDto] {
        self.terrain.as_deref().unwrap_or(&[])
    }

    fn actions_all(&self) -> Cow<'_, [ActionDto]> {
        Cow::Borrowed(self.actions.as_deref().unwrap_or(&[]))
    }

    fn actions_by_kind(&self, kind: &str) -> Cow<'_, [ActionDto]> {
        let filtered = self
            .actions
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|a| a.kind.as_deref() == Some(kind))
            .cloned()
            .collect();
        Cow::Owned(filtered)
    }

    fn is_allowed_action(&self, id: &str) -> bool {
        self.actions
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .any(|a| a.id.as_deref() == Some(id))
    }
}
