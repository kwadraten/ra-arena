use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use vera20k_core::{
    headless_scenario::{HeadlessScenario, battle_session, load_session},
    sim::{house_state::HouseDifficulty, intern::InternedId, world::Simulation},
    skirmish_launch::{
        AiDifficulty, LaunchCountry, LaunchStartPosition, LaunchTeam, SkirmishLaunchSession,
    },
};

use crate::config::MatchConfig;

pub type Cell = (u16, u16);

pub struct Match {
    pub scene: HeadlessScenario,
    pub launch: SkirmishLaunchSession,
    /// One house per configured seat, in seat order.
    pub owners: Vec<InternedId>,
    pub starts: Vec<Cell>,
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
/// Hard AI that no controller drives; no other house plays.
pub fn prove_native_ai(
    sim: &Simulation,
    owners: &[InternedId],
    controlled: usize,
) -> Result<NativeAiProof> {
    ensure!(
        controlled < owners.len(),
        "expected at least one built-in AI seat"
    );
    let non_passive_houses = sim
        .houses()
        .iter()
        .filter(|(_, h)| !h.multiplay_passive())
        .count();
    let house = |id: &InternedId| sim.houses().get(id).filter(|h| !h.multiplay_passive());
    ensure!(
        non_passive_houses == owners.len()
            && owners[..controlled]
                .iter()
                .all(|id| house(id).is_some_and(|h| h.is_human()))
            && owners[controlled..].iter().all(|id| {
                house(id).is_some_and(|h| {
                    !h.is_human() && h.difficulty() == HouseDifficulty::Hard && !h.command_driven()
                })
            }),
        "expected only built-in Hard AI opponents after the controlled seats"
    );
    Ok(NativeAiProof {
        non_passive_houses,
        human: false,
        difficulty: "hard",
        command_driven: false,
    })
}

fn team(team: Option<u8>) -> LaunchTeam {
    team.map_or(LaunchTeam::None, LaunchTeam::Team)
}

pub fn launch(retail: &Path, cfg: &MatchConfig) -> Result<Match> {
    cfg.validate()?;
    let controlled = cfg.controlled_seats();
    let natives = &cfg.seats[controlled..];
    let opponents: Vec<_> = natives
        .iter()
        .map(|seat| (LaunchCountry::ALL[seat.country], AiDifficulty::Hard))
        .collect();
    let mut launch = battle_session(&cfg.map, &opponents);
    for (ai, seat) in launch.opponents.iter_mut().zip(natives) {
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
    options.fog_of_war = cfg.fog_of_war.unwrap_or(true);
    options.shroud = true;
    options.crates = false;
    options.ally_change_allowed = false;
    let mut scene =
        load_session(retail, &cfg.map, cfg.seed, launch.clone()).map_err(|e| anyhow!("{e}"))?;
    scene.runtime.simulation.set_arena_effect_rules(true);
    let sim = scene.sim();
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
    })
}
