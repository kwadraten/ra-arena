use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use serde::Serialize;
use vera20k_core::{
    headless_scenario::{HeadlessScenario, battle_session, load_session},
    sim::{house_state::HouseDifficulty, intern::InternedId, world::Simulation},
    skirmish_launch::{AiDifficulty, LaunchCountry, LaunchStartPosition, SkirmishLaunchSession},
};

use crate::config::MatchConfig;

pub type Cell = (u16, u16);

pub struct Match {
    pub scene: HeadlessScenario,
    pub launch: SkirmishLaunchSession,
    pub owners: [InternedId; 2],
    pub starts: [Cell; 2],
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeAiProof {
    pub non_passive_houses: usize,
    pub human: bool,
    pub difficulty: &'static str,
    pub command_driven: bool,
}

pub fn prove_native_ai(sim: &Simulation, owners: [InternedId; 2]) -> Result<NativeAiProof> {
    let [p1, p2] = owners;
    let house = sim
        .houses()
        .get(&p2)
        .ok_or_else(|| anyhow!("missing p2 house"))?;
    let non_passive_houses = sim
        .houses()
        .iter()
        .filter(|(_, h)| !h.multiplay_passive())
        .count();
    ensure!(
        non_passive_houses == 2
            && sim
                .houses()
                .get(&p1)
                .is_some_and(|h| h.is_human() && !h.multiplay_passive())
            && !house.multiplay_passive()
            && !house.is_human()
            && house.difficulty() == HouseDifficulty::Hard
            && !house.command_driven(),
        "expected exactly one built-in Hard AI opponent at seat 2"
    );
    Ok(NativeAiProof {
        non_passive_houses,
        human: house.is_human(),
        difficulty: "hard",
        command_driven: house.command_driven(),
    })
}

pub fn launch(retail: &Path, cfg: &MatchConfig) -> Result<Match> {
    cfg.validate()?;
    let opponents = cfg
        .native_ai_side
        .map(|country| (LaunchCountry::ALL[country], AiDifficulty::Hard));
    let mut launch = battle_session(&cfg.map, opponents.as_slice());
    if let Some(ai) = launch.opponents.first_mut() {
        ai.color_index = cfg.seats[1].color;
        ai.start_position = LaunchStartPosition::Position(cfg.seats[1].start_waypoint);
    }
    let template = launch.humans.remove(0);
    for (i, seat) in cfg.seats[..cfg.controlled_seats()].iter().enumerate() {
        let mut human = template.clone();
        human.name.clone_from(&seat.name);
        human.raw_slot_index = Some(i as u8);
        human.slot.country = LaunchCountry::ALL[seat.country];
        human.slot.color_index = seat.color;
        human.slot.start_position = LaunchStartPosition::Position(seat.start_waypoint);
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
    let owner = |i: usize| {
        sim.session()
            .start_slot_houses()
            .get(&u32::from(cfg.seats[i].start_waypoint))
            .copied()
            .filter(|id| {
                sim.houses().get(id).is_some_and(|h| {
                    h.is_human() == (i < cfg.controlled_seats()) && !h.multiplay_passive()
                })
            })
            .ok_or_else(|| {
                anyhow!("seat {i} start slot did not resolve to the expected house kind")
            })
    };
    let owners = [owner(0)?, owner(1)?];
    ensure!(
        owners[0] != owners[1]
            && sim
                .houses()
                .iter()
                .filter_map(|(id, h)| (!h.multiplay_passive()).then_some(*id))
                .all(|id| owners.contains(&id)),
        "expected exactly two separate non-passive houses"
    );
    let start = |i: usize| {
        let waypoint = cfg.seats[i].start_waypoint;
        scene
            .map
            .waypoints
            .get(&u32::from(waypoint))
            .map(|wp| (wp.rx, wp.ry))
            .ok_or_else(|| anyhow!("start waypoint {waypoint} is missing from the map"))
    };
    let starts = [start(0)?, start(1)?];
    ensure!(starts[0] != starts[1], "start waypoints share a cell");
    Ok(Match {
        scene,
        launch,
        owners,
        starts,
    })
}
