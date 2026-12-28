//! Read-only inputs for the offline director; never changes the match clock.

use super::{Loaded, Simulation};
use crate::{
    app::{AppState, input::camera},
    map::entities::EntityCategory,
    render::locomotor_visual,
    sim::intern::InternedId,
    skirmish_launch::{LaunchHumanRole, LaunchStartPosition},
    util::lepton::absolute_leptons_to_screen,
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
                let entities = sim.entities();
                let hp = entities.health(id)?.current();
                if hp <= 0 || !entities.is_object_alive(id) || entities.in_limbo(id) {
                    return None;
                }
                let seat = seats.iter().position(|seat| seat.owner == entity.owner())? + 1;
                Some(json!([id, entity.position.rx(), entity.position.ry(), hp, seat]))
            })
            .collect(),
    )
}

pub(super) struct Projection {
    camera: [f32; 2],
    zoom: f32,
    origin: [f32; 2],
    viewport: [u32; 4],
}

impl Projection {
    pub(super) fn current(state: &AppState) -> Self {
        let renderer = &state.renderer;
        let screen = state.frontend.chrome.screen();
        let input = &state.match_state.input;
        let rect = camera::tactical_viewport_px(
            &state.platform,
            renderer,
            screen,
            state.match_state.match_presentation.sidebar_layout_spec(),
            &state.settings,
        );
        let (x, y) = renderer.tactical_zoom(screen).map_or((0, 0), |view| view.origin);
        Self {
            // BatchRenderer::update_cameras snaps the world camera before drawing.
            camera: [input.camera_x().round(), input.camera_y().round()],
            zoom: input.zoom_level() * renderer.frame_scale(screen),
            origin: [x as f32, y as f32],
            viewport: renderer.frame_to_composition(screen, rect),
        }
    }

    fn screen(&self, (x, y): (f32, f32)) -> [f32; 2] {
        [
            (x - self.camera[0]) * self.zoom + self.origin[0],
            (y - self.camera[1]) * self.zoom + self.origin[1],
        ]
    }

    pub(super) fn project(
        &self,
        sim: &Simulation,
        seats: &[Seat],
        points: &[[i32; 3]],
        units: &[u64],
    ) -> Value {
        let [x, y, w, h] = self.viewport.map(|value| value as f32);
        let bounds = [
            self.camera[0] + x / self.zoom,
            self.camera[1] + y / self.zoom,
            self.camera[0] + (x + w) / self.zoom,
            self.camera[1] + (y + h) / self.zoom,
        ];
        let projected: Vec<_> = points
            .iter()
            .map(|&[x, y, z]| self.screen(absolute_leptons_to_screen(x, y, z)))
            .collect();
        let entities: Vec<_> = units
            .iter()
            .filter_map(|&id| {
                let entities = sim.entities();
                let entity = entities.get(id)?;
                if !entities.is_object_alive(id)
                    || entities.in_limbo(id)
                    || !seats.iter().any(|seat| seat.owner == entity.owner())
                {
                    return None;
                }
                let (x, y) = locomotor_visual::screen_position(entity, locomotor_visual::HighTerrainLift::Native);
                let y = y - f32::from(sim.entities().ion_blast_lift_pixels(entity.stable_id()));
                let screen = self.screen((x, y));
                let visible = bounds[0] <= x && x < bounds[2] && bounds[1] <= y && y < bounds[3];
                Some(json!({
                    "id": id,
                    "type": sim.interner().resolve(entity.type_ref()),
                    "leptons": camera::entity_lepton_coord(sim, entity, entities.status(id).is_some_and(|s| s.on_bridge())),
                    "screen": screen,
                    "visible": visible,
                    "mobile": entity.category() != EntityCategory::Structure,
                }))
            })
            .collect();
        json!({
            // Isometric world pixels, in [left, top, right, bottom) order.
            "world_bounds": bounds,
            "viewport": [x + self.origin[0], y + self.origin[1], w, h],
            "points": projected,
            "units": entities,
        })
    }
}
