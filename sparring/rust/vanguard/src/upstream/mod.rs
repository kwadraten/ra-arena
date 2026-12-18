use serde::{Deserialize,Serialize};
use crate::sim::command::Command;
pub(crate) mod chores;
pub mod vanguard;
pub mod view;

pub(crate) use chores::{
    CrateHunt, CrateScouts, Garrisons, PrismSquad, RocketeerSquad, SlaveMiners, Spies,
    TechBuildings, deploy_spare_mcvs, fight_drones, mastermind_overload, repair_buildings,
    sell_for_miner, tend_miners, wall_site, wall_to_build,
};
pub use view::BotView;

/// A bot's interface: once per frame, look at the world and push orders.
pub trait Bot {
    fn think(&mut self, view: &BotView<'_>, orders: &mut Vec<Command>);
    /// A few lines on what the bot is doing and why, for spectators.
    fn status(&self) -> Vec<String> {
        Vec::new()
    }
    /// Its plans as lines on the map, for spectators.
    fn markers(&self) -> Vec<BotMarker> {
        Vec::new()
    }
    /// Units on an errand that [`chores::engage`] leaves as ordered
    /// (scouts, spies, crate runners, repair trips, captives on their way
    /// to the Grinder).
    fn errand_units(&self) -> Vec<u64> {
        Vec::new()
    }
}

/// A plan of a bot drawn on the map: a line from `from` to `to` (cells).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotMarker {
    pub from: (u16, u16),
    pub to: (u16, u16),
    pub kind: MarkerKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerKind {
    /// The army and what it attacks.
    Attack,
    /// The army or a scout looking for the enemy.
    Search,
    /// Units at home and where they gather for the next wave.
    Gather,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BotRng(u64);

impl BotRng {
    pub fn new(seed: u32) -> Self {
        Self(u64::from(seed) ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u32(&mut self) -> u32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 { 0 } else { self.next_u32() % n }
    }
}

