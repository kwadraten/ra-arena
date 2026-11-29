//! Read-only inputs for the offline director; never changes the match clock.

use super::{Loaded, Simulation};
use crate::{
    sim::intern::InternedId,
    skirmish_launch::{LaunchHumanRole, LaunchStartPosition},
};
use anyhow::Result;
use serde_json::{Value, json};

pub(super) struct Seat {
    pub owner: InternedId,
    name: String,
    pub start: [u16; 2],
}

pub(super) fn seats(loaded: &Loaded, sim: &Simulation) -> Result<Vec<Seat>> {
    let launch = loaded
        .replay
        .standalone_startup()?
        .launch_descriptor(&loaded.replay.header.map_name)?;
    let session = launch.session();
    let slots = session
        .humans
        .iter()
        .filter(|row| row.role != LaunchHumanRole::Observer)
        .map(|row| (row.slot.start_position, row.name.clone()))
        .chain(session.opponents.iter().enumerate().map(|(i, row)| {
            let name = if session.opponents.len() == 1 {
                "Hard AI".to_owned()
            } else {
                format!("Hard AI {}", i + 1)
            };
            (row.start_position, name)
        }));
    let mut out = Vec::new();
    for (start, name) in slots {
        let LaunchStartPosition::Position(index) = start else {
            return Ok(Vec::new());
        };
        let key = u32::from(index);
        let (Some(&owner), Some(&(x, y))) = (
            sim.session().start_slot_houses().get(&key),
            sim.session().mp_start_waypoints().get(&key),
        ) else {
            return Ok(Vec::new());
        };
        if sim
            .houses()
            .get(&owner)
            .is_none_or(|house| house.multiplay_passive())
            || out.iter().any(|seat: &Seat| seat.owner == owner)
        {
            return Ok(Vec::new());
        }
        out.push(Seat {
            owner,
            name,
            start: [x, y],
        });
    }
    Ok(out)
}

pub(super) fn metadata(loaded: &Loaded, seats: &[Seat], lock: Option<usize>) -> Value {
    let ending = loaded.replay.ending();
    let rows = ending
        .and_then(|end| end.terminal_score())
        .map(|score| score.rows.as_slice())
        .unwrap_or_default();
    let survivors = seats
        .iter()
        .enumerate()
        .filter(|(_, seat)| {
            rows.iter()
                .any(|row| row.owner == seat.owner && row.survived)
        })
        .collect::<Vec<_>>();
    let winner = if let [(i, _)] = survivors.as_slice() {
        Some(i + 1)
    } else {
        None
    };
    let view = seats.iter().enumerate().map(|(i, seat)| json!({
        "name":seat.name,
        "start":(lock.is_none() || lock == Some(i+1)).then_some(seat.start),
        "score":if lock.is_none() { rows.iter().find(|row| row.owner == seat.owner).map(|row| row.score) } else { None },
    })).collect::<Vec<_>>();
    json!({"map":loaded.replay.header.map_name,"seats":view,"winner":winner})
}

pub(super) fn probe(sim: &Simulation, seats: &[Seat]) -> Value {
    // A compact snapshot, not serialized world state. The director compares
    // consecutive samples within each highlight window to find the action.
    Value::Array(
        sim.entities()
            .iter_sorted()
            .filter_map(|(id, entity)| {
                let hp = entity.health.current();
                if hp <= 0
                    || !entity.lifecycle.object_alive()
                    || entity.in_limbo()
                    || !seats.iter().any(|seat| seat.owner == entity.owner())
                {
                    return None;
                }
                Some(json!([id, entity.position.rx(), entity.position.ry(), hp]))
            })
            .collect(),
    )
}
