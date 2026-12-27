use vera20k_core::{
    map::{cell_index::NativeCellIdentity, entities::EntityCategory},
    rules::{object_type::ObjectType, ruleset::RuleSet},
    sim::{
        cell_rect::cell_is_in_playfield_height_aware, cloak_disguise::VisualCharacterQuery,
        game_entity::GameEntity, intern::InternedId, mission::MissionCom,
        movement::locomotor::MovementLayer, vision::cell_shroud_lattice,
        world::Simulation,
    },
};

use crate::policy::{Relation, in_wire_bounds};

pub fn relation(sim: &Simulation, viewer: InternedId, owner: InternedId) -> Relation {
    let Some(house) = sim.houses().get(&owner) else {
        return Relation::Unknown;
    };
    if viewer == owner {
        Relation::Own
    } else if sim
        .house_alliances()
        .is_allied(sim.interner(), viewer, owner)
    {
        Relation::Ally
    } else if house.multiplay_passive() {
        Relation::Neutral
    } else {
        Relation::Enemy
    }
}

pub fn in_world(sim: &Simulation, id: u64, e: &GameEntity) -> bool {
    #[cfg(vera_adaptive)]
    {
        let _ = (sim, id);
        e.is_active()
            && e.is_alive()
            && !e.in_limbo()
            && e.lifecycle.cell_marked()
            && !e.passenger_role().is_inside_transport()
            && e.active_tube().is_none()
            && e.movement_layer_or_ground() != MovementLayer::Underground
    }
    #[cfg(not(vera_adaptive))]
    {
        let entities = sim.entities();
        entities.is_active(id)
            && entities.is_alive(id)
            && !entities.in_limbo(id)
            && entities.status(id).is_some_and(|s| s.cell_marked())
            && !e.passenger_role().is_inside_transport()
            && e.active_tube().is_none()
            && e.movement_layer_or_ground() != MovementLayer::Underground
    }
}

pub(crate) fn mission_matches(
    sim: &Simulation,
    id: u64,
    matches: impl FnOnce(&MissionCom) -> bool,
) -> bool {
    #[cfg(vera_adaptive)]
    {
        sim.entities()
            .get(id)
            .is_some_and(|entity| matches(&entity.mission))
    }
    #[cfg(not(vera_adaptive))]
    {
        sim.entities()
            .mission(id)
            .is_some_and(|mission| matches(&mission))
    }
}

pub(crate) fn health_current(sim: &Simulation, id: u64) -> Option<i32> {
    #[cfg(vera_adaptive)]
    {
        sim.entities().get(id).map(|entity| entity.health.current())
    }
    #[cfg(not(vera_adaptive))]
    {
        sim.entities().health(id).map(|health| health.current())
    }
}

pub(crate) fn is_offline(sim: &Simulation, id: u64) -> bool {
    #[cfg(vera_adaptive)]
    {
        sim.entities()
            .get(id)
            .is_some_and(|entity| entity.deactivated.is_offline())
    }
    #[cfg(not(vera_adaptive))]
    {
        sim.entities().status(id).is_some_and(|status| status.is_offline())
    }
}

pub(crate) fn is_warped_out(sim: &Simulation, id: u64) -> bool {
    #[cfg(vera_adaptive)]
    {
        sim.entities()
            .get(id)
            .is_some_and(|entity| entity.is_warped_out())
    }
    #[cfg(not(vera_adaptive))]
    {
        sim.entities().is_warped_out(id)
    }
}

pub fn category(e: &GameEntity, ty: &ObjectType) -> &'static str {
    match e.category() {
        EntityCategory::Structure => "building",
        EntityCategory::Aircraft => "aircraft",
        EntityCategory::Infantry => "infantry",
        EntityCategory::Unit if ty.naval => "naval",
        EntityCategory::Unit => "vehicle",
    }
}

/// State of a world cell on a live seat's flat shroud lattice. Sight and gap
/// flags are stored at the projected location, not at the world coordinates.
/// As in FogState::shows_objects_to, either sample can show an odd-height cell.
/// An absent native slot never proves sight or prior exploration to Arena.
#[derive(Clone, Copy, Default)]
pub(crate) struct GroundSight {
    pub explored: bool,
    pub visible: bool,
}

pub(crate) fn ground_sight(sim: &Simulation, viewer: InternedId, x: u16, y: u16) -> GroundSight {
    let fog = sim.fog();
    let current = sim.session().game_options().fog_of_war;
    let mut result = GroundSight::default();
    let mut sample = |x, y| {
        let known = fog.is_cell_revealed(viewer, x, y);
        result.explored |= known;
        let lit = if current {
            fog.is_cell_visible(viewer, x, y)
        } else {
            known
        };
        result.visible |= lit
            && !fog.is_cell_gap_covered(viewer, x, y)
            && !fog.arena_cell_has_hostile_gap(viewer, x, y);
    };
    if let Some(terrain) = sim.resolved_terrain() {
        let (first, next) = cell_shroud_lattice(terrain, (x, y));
        for slot in [Some(first), next].into_iter().flatten() {
            if let NativeCellIdentity::Real(index) = slot {
                let cell = &terrain.cells()[index];
                sample(cell.rx, cell.ry);
            }
        }
    } else {
        sample(x, y);
    }
    result
}

pub(crate) fn visible_ground(sim: &Simulation, viewer: InternedId, x: u16, y: u16) -> bool {
    // The engine can reveal a defeated house's map for post-defeat viewing.
    // Arena never grants that observer view to a bot during the outcome delay.
    if sim
        .houses()
        .get(&viewer)
        .is_none_or(|h| h.is_defeated() || h.has_lost())
    {
        return false;
    }
    ground_sight(sim, viewer, x, y).visible
}

pub fn visible_contact(
    sim: &Simulation,
    rules: &RuleSet,
    viewer: InternedId,
    id: u64,
) -> Option<(&'static str, Relation)> {
    inspect_visible(sim, rules, viewer, id, true)
}

// Scenery and allied structures can obstruct a visible cell without
// qualifying for a target handle. Apply the same detection and sight tests.
pub(crate) fn visible_occupant(sim: &Simulation, rules: &RuleSet, viewer: InternedId, id: u64) -> bool {
    inspect_visible(sim, rules, viewer, id, false).is_some()
}

fn inspect_visible(sim: &Simulation, rules: &RuleSet, viewer: InternedId, id: u64,
                   targetable_only: bool) -> Option<(&'static str, Relation)> {
    let e = sim.entities().get(id)?;
    let ty = vera20k_core::sim::world::entity_object_type(sim.interner(), e, rules)?;
    if !in_world(sim, id, e) || ty.invisible || ty.invisible_in_game {
        return None;
    }
    let relation = relation(sim, viewer, e.owner());
    let neutral_tech = e.category() == EntityCategory::Structure
        && (ty.capturable || ty.can_be_occupied)
        && !ty.bridge_repair_hut;
    if targetable_only && !matches!(relation, Relation::Enemy) && !(relation == Relation::Neutral && neutral_tech) {
        return None;
    }
    let (x, y) = (e.position.rx(), e.position.ry());
    let fog = sim.fog();
    if !in_wire_bounds(x.into(), y.into())
        || !visible_ground(sim, viewer, x, y)
        || fog.is_object_fogged(viewer, id)
        || !sim.effective_shared_cell_dummy().detached(|| {
            cell_is_in_playfield_height_aware(
                (x.into(), y.into()),
                sim.playfield_bounds(),
                sim.resolved_terrain(),
            )
        })
    {
        return None;
    }
    let sensed = fog.senses_object_for_house(viewer, e);
    let disguised = e.seldom.disguise.as_ref().is_some_and(|d| d.is_disguised());
    let visible = e.visual_character(
        ty.cloaking_stages(rules.general.cloaking_stages),
        ty.invisible,
        false,
        VisualCharacterQuery::screen(true, true, sensed, false, false, false),
    );
    visibility_gate(
        e.cloak().is_some_and(|c| c.is_fully_cloaked()),
        sensed,
        disguised,
        fog.detects_disguise_for_house(viewer, x, y),
        visible,
    )
    .then(|| (category(e, ty), relation))
}

fn visibility_gate(
    cloaked: bool,
    sensed: bool,
    disguised: bool,
    detected: bool,
    visual: u8,
) -> bool {
    (!cloaked || sensed) && (!disguised || detected) && visual < 5
}

pub fn health5(hp: i32, max: i32) -> i32 {
    if max <= 0 {
        return 0;
    }
    ((i64::from(hp) * 20 / i64::from(max)).clamp(i64::from(hp > 0), 20) * 5) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloak_and_disguise_require_independent_detection() {
        assert!(visibility_gate(false, false, false, false, 0));
        assert!(!visibility_gate(true, false, false, true, 0));
        assert!(!visibility_gate(true, true, true, false, 0));
        assert!(visibility_gate(true, true, true, true, 0));
        assert!(!visibility_gate(false, true, false, true, 5));
    }

    #[test]
    fn enemy_health_never_rounds_up() {
        assert_eq!(health5(59, 100), 55);
        assert_eq!(health5(99, 100), 95);
        assert_eq!(health5(1, 100), 5);
        assert_eq!(health5(0, 100), 0);
        assert_eq!(health5(i32::MAX, i32::MAX), 100);
    }
}
