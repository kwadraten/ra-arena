//! Optional own-object and visible-cell observations. Mirror the simulation's
//! extension reader, including the weapon selection and firing checks.
use super::{Cell, Checks, WIRE_MAX};
use std::fmt::Write;
use vera20k_core::{
    map::resolved_terrain::{overlay_reduced_zone_type, zone_class},
    rules::locomotor_type::{MovementZone as Z, SpeedType as S},
    sim::{combat::TargetKind, game_entity::GameEntity, movement::locomotor::MovementLayer},
};

pub(super) fn combat(
    checks: &Checks,
    id: u64,
    e: &GameEntity,
    building: bool,
    turret: bool,
    row: &mut String,
) {
    let sim = checks.sim;
    let frame = sim.session().binary_frame();
    // The adaptive engine still stores these components on GameEntity.
    #[cfg(vera_adaptive)]
    let (rearm, facing, target) = (
        e.seldom.rearm_timer,
        e.body_facing_byte(frame),
        e.attack_target.target(),
    );
    #[cfg(not(vera_adaptive))]
    let (rearm, facing, target) = (
        sim.entities().rearm_timer(id).unwrap_or_default(),
        sim.entities().body_facing_byte(id, frame).unwrap_or_default(),
        sim.entities().attack_target_of(id),
    );
    let ready = rearm.remaining(frame as i32) == 0;
    let barrel = if !turret {
        -1
    } else if building {
        i32::from(facing)
    } else {
        e.barrel_facing
            .as_ref()
            .map_or(-1, |t| i32::from(t.current(frame) >> 8))
    };
    let bits = e.veterancy.raw().bits() as i32;
    let mut flags = i32::from(ready)
        | (i32::from(building && e.building_online()) << 1)
        | (i32::from(building && e.in_construction_bstate()) << 2)
        | (i32::from(e.is_fully_deployed()) << 3)
        | (i32::from(e.cloak().is_some_and(|c| c.is_fully_cloaked())) << 4)
        | (i32::from(e.parasite.eater().is_some()) << 5);
    let mut object = 0;
    let (mut x, mut y) = (-1, -1);
    if let Some(target) = target {
        match target {
            TargetKind::Entity(t)
                if t <= WIRE_MAX
                    && (sim
                        .entities()
                        .get(t)
                        .is_some_and(|u| u.owner() == checks.owner)
                        || super::visible_contact(sim, checks.rules, checks.owner, t)
                            .is_some()) =>
            {
                object = t
            }
            TargetKind::Cell(a, b) if checks.visible_cell((a, b)) => {
                (x, y) = (i32::from(a), i32::from(b))
            }
            _ => {}
        }
        if object != 0 || x >= 0 {
            let (range, fire) = vera20k_core::sim::world::techno_ai::target_check(
                sim.occupancy(),
                sim.entities(),
                sim.bombs(),
                sim.voxel_anims(),
                sim.interner(),
                sim.terrain_objects(),
                sim.session(),
                sim.fog(),
                sim.house_alliances(),
                sim.active_wave_links(),
                sim.houses(),
                sim.resolved_terrain(),
                sim.overlay_grid(),
                sim.power_states(),
                checks.rules,
                id,
                target,
            );
            flags |= (i32::from(range) << 6) | (i32::from(fire) << 7);
        }
    }
    write!(
        row,
        "\tcombat\t{flags}\t{facing}\t{barrel}\t{bits}\t{object}\t{x}\t{y}"
    )
    .unwrap();
}

pub(super) fn terrain(checks: &Checks, (x, y): Cell, row: &mut String) {
    let sim = checks.sim;
    let grid = sim.resolved_terrain().unwrap();
    let cell = grid.cell(x, y).unwrap();
    let overlay = sim.overlay_grid().map(|g| g.cell(x, y));
    let ore = overlay.map_or(-1, |c| {
        vera20k_core::map::tiberium_cell::tiberium_value(
            c.overlay_id,
            c.overlay_data,
            checks.rules.overlay_registry(),
            &checks.rules.tiberium_types,
        )
        .map_or(0, i32::from)
    });
    let blocked = sim
        .occupancy()
        .first_building_on_layer(x, y, MovementLayer::Ground)
        .is_some()
        || overlay
            .and_then(|c| c.overlay_id)
            .and_then(|id| checks.rules.overlay_registry().flags(id))
            .and_then(|flags| overlay_reduced_zone_type(Some(flags)))
            .is_some_and(|zone| matches!(zone, zone_class::WALL | zone_class::IMPASSABLE));
    let costs = grid.land_speed_costs(i32::from(cell.land_type));
    let mut mask = 0;
    for (i, speed) in [
        S::Foot,
        S::Track,
        S::Wheel,
        S::Hover,
        S::Winged,
        S::Float,
        S::Amphibious,
        S::FloatBeach,
    ]
    .into_iter()
    .enumerate()
    {
        if costs
            .cost_for_speed_type(speed)
            .is_some_and(|cost| !cost.is_zero())
        {
            mask |= 1 << i;
        }
    }
    use vera20k_core::sim::bridge_state::{ordinary, ramp_repair::Family};
    let deck = if cell.bridge_facts.has_structural_bridge() {
        1
    } else if overlay.and_then(|c| c.overlay_id).is_some_and(|id| {
        [Family::Low, Family::High]
            .into_iter()
            .any(|family| ordinary::standing(i32::from(id), family))
    }) {
        2
    } else {
        0
    };
    write!(
        row,
        "\tground\t{}\t{}\t{}\t{mask}\t{ore}",
        cell.level,
        deck,
        u8::from(blocked)
    )
    .unwrap();
    if let Some(zones) = sim.zone_grid() {
        for kind in [
            Z::Normal,
            Z::Crusher,
            Z::Destroyer,
            Z::AmphibiousDestroyer,
            Z::AmphibiousCrusher,
            Z::Amphibious,
            Z::Subterranean,
            Z::Infantry,
            Z::InfantryDestroyer,
            Z::Fly,
            Z::Water,
            Z::WaterBeach,
            Z::CrusherAll,
        ] {
            let zone = zones
                .get_zone_id_native(grid, (x, y), kind, false)
                .unwrap_or(u32::MAX);
            write!(row, "\t{}", zone as i32).unwrap();
        }
    }
}
