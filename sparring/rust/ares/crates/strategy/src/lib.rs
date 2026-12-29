//! Deterministic strategic search. Inputs are estimates from legal observations.
//! This crate owns no action handles, game state, clock, files, or global cache.
pub mod belief;
pub mod campaign;
pub mod deployment;
pub mod director;
pub mod expansion;
pub mod garrison;
pub mod lanchester;
pub mod outlook;
pub mod pomcp;
pub mod position;
pub mod production;
pub mod race;
pub mod reactions;
pub mod response;
pub mod seat;
pub mod style;
pub mod timing;
pub mod zone;

/// Compose one implementation per decision for each bot. Solvers only see
/// value data from the current observation, never executable game actions.
#[derive(Clone, Copy)]
pub struct Algorithms {
    pub production: production::Scheduler,
    pub campaign: campaign::Allocator,
    pub deployment: deployment::Select,
    pub response: response::Select,
}
impl Default for Algorithms {
    fn default() -> Self {
        Self {
            production: production::beam,
            campaign: campaign::allocate,
            deployment: deployment::select,
            response: response::select,
        }
    }
}
