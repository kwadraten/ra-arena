//! Static gun candidates and direct coordinate fire. Keep structures out of the mobile
//! actor list and the movement/transport path. The engine's mobile
//! click projection tests rally/undeploy permissions for a building, so a gun
//! uses the engine's own power, selection, weapon and range queries directly.
use super::*;
use vera20k_core::sim::combat::{
    can_fire_at_target_in_query,
    fire_error::FireError,
    line_of_fire::{CellBuildings, LineOfFireInputs},
};

impl<'a> Checks<'a> {
    // The engine accepts ForceAttackCell independently of the UI click. Check only
    // public geometry and the gun itself, never probe target contents,
    // terrain height, lines of fire or a hidden target's selected weapon.
    pub(super) fn ground_weapons<'b>(&'b self, ty: &'b ObjectType) -> impl Iterator<Item=(i32, i32)> + 'b {
        (0..2).filter_map(move |i| {
            let w = self.rules.weapon(ty.weapon_at(i)?)?;
            let wh = self.rules.warhead(w.warhead.as_deref()?)?;
            (self.rules.weapon_projectile(w)?.ag && !wh.temporal && w.range_leptons > 0)
                .then_some((w.minimum_range_leptons.max(0), w.range_leptons))
        })
    }

    pub(super) fn direct_ground_fire(&self, order: &Order) -> Option<Command> {
        let (gun, ty) = match order.kind {
            Kind::TurretFire => self.manual_turret(order.subject)?,
            Kind::FireGround if self.capability(order.subject, Kind::FireGround) =>
                self.actor(order.subject)?,
            _ => return None,
        };
        let (x, y) = order.cell()?;
        if x >= 512 || y >= 512 || !self.sim.playfield_bounds()?
            .contains_geometry_packed(x.into(), y.into()) { return None; }
        let dx = i64::from(x) - i64::from(gun.position.rx());
        let dy = i64::from(y) - i64::from(gun.position.ry());
        let d2 = (dx * dx + dy * dy) * 65536;
        (d2 > 0 && self.ground_weapons(ty).any(|(min, max)|
            (i64::from(min).pow(2)..=i64::from(max).pow(2)).contains(&d2)))
            .then_some(Command::ForceAttackCell { attacker_id: order.subject, target_rx: x, target_ry: y })
    }

    pub(super) fn manual_turret(&self, id: u64) -> Option<(&'a GameEntity, &'a ObjectType)> {
        let (e, ty) = self.own_building(id)?;
        let sim = self.sim;
        if !ty.selectable
            || ty.no_manual_fire()
            || ty.spawned
            || e.in_construction_bstate()
            || mission_matches(sim, id, |mission| {
                [mission.current().known(), mission.queued().known()]
                    .contains(&Some(MissionType::Construction))
            })
            || e.berserk.is_active()
            || is_warped_out(sim, id)
            || e.is_warping_in()
            || is_offline(sim, id)
            || sim.entities().is_under_emp(id)
            // Same gate as power_system::is_building_powered. PowerStates
            // exposes a public per-house read, not its backing map.
            || ty.powered
                && ty.power_drain() > 0
                && sim.power_states().get(&e.owner()).is_some_and(|p| !p.has_full_power())
            || !sim.object_is_selectable(id, self.rules)
            || self.role(e, ty) != Role::Combat
        {
            return None;
        }
        Some((e, ty))
    }
    pub(crate) fn offers_static_fire(&self, id: u64) -> bool {
        self.manual_turret(id).is_some()
    }
    pub(super) fn static_fire(&self, o: &Order) -> Option<Command> {
        let id = o.subject;
        let (e, ty) = self.manual_turret(id)?;
        let sim = self.sim;
        let target = match o.kind {
            Kind::Attack | Kind::ForceTarget if o.arg2 == 0 && o.arg1 != id => {
                let other = sim.entities().get(o.arg1)?;
                let p = (other.position.rx(), other.position.ry());
                if !self.visible_cell(p)
                    || visible_contact(sim, self.rules, self.owner, o.arg1)?.1 != Relation::Enemy
                {
                    return None;
                }
                let obj = vera20k_core::sim::world::entity_object_type(
                    sim.interner(),
                    other,
                    self.rules,
                )?;
                if obj.immune {
                    return None;
                }
                if o.kind == Kind::Attack {
                    if !obj.legal_target || sim.selected_warhead_type_immune(self.rules, id, o.arg1)
                    {
                        return None;
                    }
                } else if !near(e, p) || obj.legal_target && !disguise_capable(obj) {
                    return None;
                }
                TargetKind::Entity(o.arg1)
            }
            Kind::ForceCell => {
                let p = o.cell()?;
                if p == (e.position.rx(), e.position.ry()) || !near(e, p) || !self.visible_cell(p) {
                    return None;
                }
                TargetKind::Cell(p.0, p.1)
            }
            _ => return None,
        };
        sim.effective_shared_cell_dummy().detached(|| {
            let cells = NativeCellQuery::canonical(sim.resolved_terrain()?);
            #[cfg(not(vera_adaptive))]
            let facts = combat_weapon::attacker_facts(e, sim.entities().mission(id)?, ty);
            #[cfg(vera_adaptive)]
            let facts = combat_weapon::attacker_facts(e, ty);
            let shot = combat_weapon::select_weapon_against_in_query(
                self.rules,
                e,
                ty,
                &facts,
                Some(&target),
                sim.entities(),
                sim.terrain_objects(),
                sim.overlay_grid(),
                sim.session().binary_frame(),
                sim.interner(),
                Some(&cells),
                Some(sim.house_alliances()),
            )?
            .1?;
            // GetFireError can return Rearm before reaching the distance test
            // (especially for a charging prism). Query CanFireAt separately,
            // including the live firing position, foundations and walls.
            if shot.weapon.damage < 0
                || !can_fire_at_target_in_query(
                    sim.entities(),
                    sim.terrain_objects(),
                    sim.overlay_grid(),
                    sim.session().binary_frame(),
                    self.rules,
                    sim.interner(),
                    id,
                    &target,
                    &cells,
                    Some(sim.house_alliances()),
                    &LineOfFireInputs {
                        overlay_grid: sim.overlay_grid(),
                        overlay_registry: Some(self.rules.overlay_registry()),
                        alliances: Some(sim.house_alliances()),
                        buildings: Some(CellBuildings::of(sim.occupancy(), sim.entities())),
                    },
                    Some(&target),
                )
                || !matches!(
                    sim.selected_weapon_fire_error(self.rules, id, target, true),
                    FireError::Ok | FireError::Facing | FireError::Rotating | FireError::Rearm
                )
            {
                return None;
            }
            match target {
                TargetKind::Cell(x, y)
                    if !shot.warhead.temporal
                        && self
                            .rules
                            .weapon_projectile(shot.weapon)
                            .is_some_and(|p| p.ag) =>
                {
                    Some(Command::ForceAttackCell {
                        attacker_id: id,
                        target_rx: x,
                        target_ry: y,
                    })
                }
                TargetKind::Entity(target_id) => Some(Command::Attack {
                    attacker_id: id,
                    target_id,
                }),
                _ => None,
            }
        })
    }
}

/// Type data only. Never expose whether a disguise currently exists.
pub(super) fn disguise_capable(obj: &ObjectType) -> bool {
    obj.agent || obj.perma_disguise || obj.disguise_when_still
}
