//! Deterministic strategic search. Inputs are estimates from legal observations.
//! This crate owns no action handles, game state, clock, files, or global cache.
pub mod belief;
pub mod campaign;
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
pub mod seat;
pub mod style;
pub mod timing;
pub mod zone;
