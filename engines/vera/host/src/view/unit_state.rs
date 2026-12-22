//! Own-unit telemetry. Object destinations must never disclose hidden targets.
use super::{Checks, WIRE_MAX};
use std::fmt::Write;
use vera20k_core::sim::game_entity::GameEntity;

pub(super) fn mobile_state(
    checks: &Checks<'_>,
    id: u64,
    e: &GameEntity,
    category: &str,
    carrier: bool,
) -> String {
    let mut state = String::new();
    use vera20k_core::sim::{
        components::NavTargetRef, mission::MissionType, movement::motion_query,
    };
    let mut current = None;
    crate::contacts::mission_matches(checks.sim, id, |mission| {
        current = mission.current().known();
        true
    });
    let mission = current
        .map_or("Unknown", |m| m.ini_section())
        .replace(' ', "_");
    let moving = motion_query::is_moving(e).map_or(-1, i32::from);
    // Never resolve an object destination into a potentially hidden cell.
    let (dx, dy) = match e.navigation.nav_com() {
        Some(NavTargetRef::Cell { rx, ry }) if rx < 512 && ry < 512 => {
            (i32::from(rx), i32::from(ry))
        }
        _ => (-1, -1),
    };
    let (ammo, max, reloading) = e.ammo().filter(|a| a.max() > 0).map_or((-1, -1, -1), |a| {
        // Airfields reload sleeping contacts during Mission_Repair.
        let pad = category == "aircraft"
            && current == Some(MissionType::Sleep)
            && e.seldom.radio_contacts.iter_live().any(|dock| {
                let Some(base) = checks.sim.entities().get(dock) else {
                    return false;
                };
                base.owner() == checks.owner
                    && base.seldom.radio_contacts.contains(id)
                    && vera20k_core::sim::world::entity_object_type(
                        checks.sim.interner(),
                        base,
                        checks.rules,
                    )
                    .is_some_and(|obj| obj.unit_reload)
                    && crate::contacts::mission_matches(checks.sim, dock, |m| {
                        m.current().known() == Some(MissionType::Repair)
                    })
            });
        let timer = e
            .ammo_reload_timer()
            .in_progress(checks.sim.session().binary_frame() as i32);
        (
            a.current(),
            a.max(),
            i32::from(a.current() < a.max() && (pad || timer)),
        )
    });
    write!(
        state,
        "\tstate\t{mission}\t{moving}\t{dx}\t{dy}\t{ammo}\t{max}\t{reloading}"
    )
    .unwrap();
    if carrier && let Some(hold) = e.passenger_role().cargo() {
        for &passenger in hold.passengers() {
            if passenger > 0
                && passenger <= WIRE_MAX
                && checks
                    .sim
                    .entities()
                    .get(passenger)
                    .is_some_and(|p| p.owner() == checks.owner)
            {
                write!(state, "\trider\t{passenger}").unwrap();
            }
        }
    }
    state
}
