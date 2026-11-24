//! Spectator selection reads the roster without changing simulation authority.
use vera20k_core::sim::{intern::InternedId, world::Simulation};

pub fn players(sim: &Simulation) -> impl Iterator<Item = InternedId> + '_ {
    sim.houses()
        .in_order()
        .filter(|house| house.is_human() && !sim.session().is_observer_house(house.name()))
        .map(|house| house.name())
}

pub fn next(sim: &Simulation, current: Option<InternedId>) -> Option<InternedId> {
    let mut players = players(sim);
    match current {
        None => players.next(),
        Some(owner) => {
            players.find(|&id| id == owner)?;
            players.next()
        }
    }
}
