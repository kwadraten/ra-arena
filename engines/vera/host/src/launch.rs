use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use vera20k_core::{
    assets::asset_manager::{AssetManager, MediaArchiveMode},
    rules::retail_sources::select_ini,
    headless_scenario::{HeadlessScenario, battle_session, load_session},
    sim::{house_state::HouseDifficulty, intern::InternedId, world::Simulation},
    skirmish_launch::{
        AiDifficulty, LaunchCountry, LaunchStartPosition, LaunchTeam, SkirmishLaunchMode, SkirmishLaunchSession,
    },
};

use crate::config::{MatchConfig, SeatConfig};

pub fn seat_ai_difficulty(seat: &SeatConfig) -> AiDifficulty {
    match seat.difficulty.as_deref() {
        Some("easy") => AiDifficulty::Easy,
        Some("normal" | "medium") => AiDifficulty::Normal,
        _ => AiDifficulty::Hard,
    }
}

pub fn seat_house_difficulty(seat: &SeatConfig) -> HouseDifficulty {
    match seat.difficulty.as_deref() {
        Some("easy") => HouseDifficulty::Easy,
        Some("normal" | "medium") => HouseDifficulty::Normal,
        _ => HouseDifficulty::Hard,
    }
}

pub type Cell = (u16, u16);

pub struct Match {
    pub scene: HeadlessScenario,
    pub launch: SkirmishLaunchSession,
    /// One house per configured seat, in seat order.
    pub owners: Vec<InternedId>,
    pub starts: Vec<Cell>,
    pub layer: Option<ModeLayer>,
}

pub struct ModeLayer {
    pub sha256: String,
    pub includes: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeAiProof {
    pub non_passive_houses: usize,
    pub human: bool,
    pub difficulty: &'static str,
    pub command_driven: bool,
}

/// Every controlled seat is a human house and every native seat a built-in
/// AI of the configured difficulty that no controller drives; no other house plays.
pub fn prove_native_ai(
    sim: &Simulation,
    owners: &[InternedId],
    controlled: usize,
    seats: &[SeatConfig],
) -> Result<NativeAiProof> {
    ensure!(
        controlled < owners.len() && seats.len() == owners.len(),
        "expected at least one built-in AI seat"
    );
    let non_passive_houses = sim
        .houses()
        .iter()
        .filter(|(_, h)| !h.multiplay_passive())
        .count();
    let house = |id: &InternedId| sim.houses().get(id).filter(|h| !h.multiplay_passive());
    let expected: Vec<HouseDifficulty> = seats[controlled..]
        .iter()
        .map(seat_house_difficulty)
        .collect();
    ensure!(
        non_passive_houses == owners.len()
            && owners[..controlled]
                .iter()
                .all(|id| house(id).is_some_and(|h| h.is_human()))
            && owners[controlled..]
                .iter()
                .zip(expected.iter())
                .all(|(id, &diff)| {
                    house(id).is_some_and(|h| {
                        !h.is_human() && h.difficulty() == diff
                    })
                }),
        "expected only built-in AI opponents with configured difficulty after the controlled seats"
    );
    let first = expected[0];
    let difficulty = if expected.iter().all(|&d| d == first) {
        match first {
            HouseDifficulty::Easy => "easy",
            HouseDifficulty::Normal => "normal",
            HouseDifficulty::Hard => "hard",
        }
    } else {
        "mixed"
    };
    Ok(NativeAiProof {
        non_passive_houses,
        human: false,
        difficulty,
        command_driven: false,
    })
}

fn team(team: Option<u8>) -> LaunchTeam {
    team.map_or(LaunchTeam::None, LaunchTeam::Team)
}

// Upstream permits a missing mode INI as an empty layer. Explicit
// Arena modes require the named layer before starting a simulation.
fn require_layer(retail: &Path, name: &str) -> Result<ModeLayer> {
    let assets = AssetManager::new(retail, MediaArchiveMode::STOCK_DIGITAL)?
        .with_ini_roots(&Default::default())?;
    let selected = select_ini(&assets, name)
        .map_err(|e| anyhow!("required mode layer {name} unavailable: {e}"))?;
    ensure!(!selected.ini.is_empty(), "empty mode layer {name}");
    Ok(ModeLayer {
        sha256: selected.source.source_sha256,
        includes: selected.included_sources.into_iter().map(|i| i.source_sha256).collect(),
    })
}

// Rebuild the same seat bindings and options during replay verification.
pub(crate) fn planned_session(cfg: &MatchConfig) -> Result<SkirmishLaunchSession> {
    let controlled = cfg.controlled_seats();
    let natives = &cfg.seats[controlled..];
    let opponents: Vec<_> = natives
        .iter()
        .map(|seat| (LaunchCountry::ALL[seat.country], seat_ai_difficulty(seat)))
        .collect();
    let mut launch = battle_session(&cfg.map, &opponents);
    if let Some(row) = cfg.stock_mode {
        launch.mode =
            SkirmishLaunchMode::stock(row).ok_or_else(|| anyhow!("unknown stock mode"))?;
    }
    // Arena's native baseline uses the pre-commander team AI. Adaptive
    // commanders use player rules and skip the difficulty opening grant.
    for (index, (ai, seat)) in launch.opponents.iter_mut().zip(natives).enumerate() {
        ai.raw_slot_index = (controlled + index) as u8;
        launch.previous_vera_slots.push(ai.raw_slot_index);
        ai.color_index = seat.color;
        ai.start_position = LaunchStartPosition::Position(seat.start_waypoint);
        ai.team = team(seat.team);
    }
    let template = launch.humans.remove(0);
    for (i, seat) in cfg.seats[..controlled].iter().enumerate() {
        let mut human = template.clone();
        human.name.clone_from(&seat.name);
        human.raw_slot_index = Some(i as u8);
        human.slot.country = LaunchCountry::ALL[seat.country];
        human.slot.color_index = seat.color;
        human.slot.start_position = LaunchStartPosition::Position(seat.start_waypoint);
        human.slot.team = team(seat.team);
        launch.humans.push(human);
    }
    let options = &mut launch.options;
    options.bases = cfg.full();
    options.unit_count = cfg.units();
    options.starting_credits = cfg.starting_credits;
    options.short_game = cfg.short_game.unwrap_or(cfg.full());
    options.super_weapons = cfg.superweapons;
    options.mcv_redeploy = cfg.full() && cfg.mcv_redeploy.unwrap_or(false);
    options.fog_of_war = cfg.fog_of_war.unwrap_or(false);
    options.shroud = true;
    options.crates = false;
    options.ally_change_allowed = false;
    Ok(launch)
}

pub(crate) fn resolve_owners(sim: &Simulation, cfg: &MatchConfig) -> Result<Vec<InternedId>> {
    let controlled = cfg.controlled_seats();
    let owners = cfg
        .seats
        .iter()
        .enumerate()
        .map(|(i, seat)| {
            sim.session()
                .start_slot_houses()
                .get(&u32::from(seat.start_waypoint))
                .copied()
                .filter(|id| {
                    sim.houses()
                        .get(id)
                        .is_some_and(|h| h.is_human() == (i < controlled) && !h.multiplay_passive())
                })
                .ok_or_else(|| {
                    anyhow!("seat {i} start slot did not resolve to the expected house kind")
                })
        })
        .collect::<Result<Vec<_>>>()?;
    let distinct = owners
        .iter()
        .enumerate()
        .all(|(i, id)| !owners[..i].contains(id));
    ensure!(
        distinct
            && sim
                .houses()
                .iter()
                .filter_map(|(id, h)| (!h.multiplay_passive()).then_some(*id))
                .all(|id| owners.contains(&id)),
        "expected one separate non-passive house per seat"
    );
    if cfg.stock_mode.is_some() {
        for (i, &a) in owners.iter().enumerate() {
            for (j, &b) in owners.iter().enumerate() {
                if i == j { continue; }
                let same_team = cfg.seats[i].team.is_some() && cfg.seats[i].team == cfg.seats[j].team;
                ensure!(
                    sim.house_alliances().is_allied(sim.interner(), a, b) == same_team,
                    "loaded alliances differ from requested teams at seats {i}, {j}"
                );
            }
        }
    }
    Ok(owners)
}

pub fn launch(retail: &Path, cfg: &MatchConfig) -> Result<Match> {
    cfg.validate()?;
    let launch = planned_session(cfg)?;
    let layer = cfg.stock_mode.map(|_| require_layer(retail, &launch.mode.override_file)).transpose()?;
    let mut scene =
        load_session(retail, &cfg.map, cfg.seed, launch.clone()).map_err(|e| anyhow!("{e}"))?;
    scene.runtime.simulation.set_arena_effect_rules(true);
    scene.runtime.simulation.set_arena_no_brute_recycle(true);
    scene.runtime.simulation.set_arena_defense(cfg.defense.is_some());
    let sim = scene.sim();
    if cfg.stock_mode.is_some() {
        ensure!(
            sim.session().multiplayer_mode_class() == Some(launch.mode.class),
            "loaded multiplayer mode does not match the requested row"
        );
    }
    let owners = resolve_owners(sim, cfg)?;
    let starts = cfg
        .seats
        .iter()
        .map(|seat| {
            let waypoint = seat.start_waypoint;
            scene
                .map
                .waypoints
                .get(&u32::from(waypoint))
                .map(|wp| (wp.rx, wp.ry))
                .ok_or_else(|| anyhow!("start waypoint {waypoint} is missing from the map"))
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        starts
            .iter()
            .enumerate()
            .all(|(i, cell)| !starts[..i].contains(cell)),
        "start waypoints share a cell"
    );
    Ok(Match {
        scene,
        launch,
        owners,
        starts,
        layer,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn missing_explicit_layer_is_an_error() {
        let dir = crate::config::game_dir(None).unwrap();
        require_layer(&dir, "MPBattleMD.ini").unwrap();
        assert!(require_layer(&dir, "RA_ARENA_NONEXISTENT_MODE.ini").is_err());
    }
}
