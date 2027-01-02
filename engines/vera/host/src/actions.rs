mod static_fire;
pub(crate) mod paths;
use vera20k_core::{
    map::{entities::EntityCategory, resolved_terrain::NativeCellQuery},
    rules::{object_type::ObjectType, ruleset::RuleSet},
    sim::{
        build_site::{LiftedUnit, can_place_building_at},
        cell_rect::cell_is_in_playfield_height_aware,
        combat::{TargetKind, combat_weapon},
        command::Command,
        game_entity::GameEntity,
        intern::InternedId,
        mission::MissionType,
        movement::locomotor::MovementLayer,
        occupancy::{CellListInsertion, OccupancyGrid, RawCellOccupationGrid},
        production::{self, CanBuild, FactoryPauseReason, FactoryView, ProductionCategory},
        world::{ArenaAction, EntryBaseAction, EntryClickAction, MoveAction, Simulation},
    },
};

use crate::{
    contacts::{health_current, in_world, is_offline, is_warped_out, mission_matches, visible_contact},
    launch::Cell,
    policy::{self, Relation, Role, TargetAction, TargetFacts},
};

pub fn factory(
    sim: &Simulation,
    owner: InternedId,
    lane: ProductionCategory,
) -> Option<FactoryView<'_>> {
    sim.production().factories().view(owner, lane)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Cell,
    ForceCell,
    Target,
    TransportTarget,
    Unit,
    Building,
    Product,
    Placement,
    WorldCell,
    WorldTarget,
    House,
    SuperWeapon,
}

macro_rules! action_kinds {
    ($($kind:ident: $name:literal => $scope:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Kind { $($kind),* }

        impl Kind {
            pub const fn name(self) -> &'static str {
                match self { $(Self::$kind => $name),* }
            }
            pub const fn scope(self) -> Scope {
                match self { $(Self::$kind => Scope::$scope),* }
            }
            pub fn from_name(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$kind),)* _ => None }
            }
        }
    };
}

include!("actions.gen.rs");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub kind: Kind,
    pub subject: u64,
    pub arg1: u64,
    pub arg2: u64,
    pub product: Option<(String, ProductionCategory)>,
    pub superweapon: Option<String>,
    /// Additional planning nodes after the ordinary first click.
    pub waypoints: Vec<Cell>,
}

impl Order {
    pub fn actor(kind: Kind, subject: u64, arg1: u64, arg2: u64) -> Self {
        Self {
            kind,
            subject,
            arg1,
            arg2,
            product: None,
            superweapon: None,
            waypoints: Vec::new(),
        }
    }

    pub fn product(kind: Kind, ty: &str, lane: ProductionCategory, (x, y): Cell) -> Self {
        Self {
            kind,
            subject: 0,
            arg1: x.into(),
            arg2: y.into(),
            product: Some((ty.into(), lane)),
            superweapon: None,
            waypoints: Vec::new(),
        }
    }

    pub fn cell(&self) -> Option<Cell> {
        let x = u16::try_from(self.arg1).ok()?;
        let y = u16::try_from(self.arg2).ok()?;
        policy::in_wire_bounds(x.into(), y.into()).then_some((x, y))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderKey {
    Object(u64),
    Production(&'static str),
    Wall(u64, u64),
    Surrender,
    SuperWeapon,
}

pub struct Checks<'a> {
    pub sim: &'a Simulation,
    pub rules: &'a RuleSet,
    pub owner: InternedId,
}

#[derive(Clone, Copy, Default)]
pub struct Extensions {
    pub undeploy: bool,
    pub superweapons: bool,
    pub paid_superweapons: bool,
    pub power_toggle: bool,
    pub surrender: bool,
    pub set_archive: bool,
    pub chrono: Option<(InternedId, Cell)>,
    /// Negotiated launch option (`terrainGems` config key): mark visible gem
    /// cells in the terrain projection. Off keeps the legacy four-column rows.
    pub terrain_gems: bool,
    /// Negotiated launch option (`harvestCargo` config key): append the
    /// visible own-harvester bale count as `cargo n` on `o` rows. Off keeps
    /// the rows exactly as controllers predating the column parse them.
    pub harvest_cargo: bool,
    /// Negotiated launch option (`mapObjects` config key): mark visible
    /// terrain objects and non-resource overlays on `t` rows and report
    /// garrison capacity on buildings that can be occupied.
    pub map_objects: bool,
    pub transport_cargo: bool,
    pub unit_state: bool,
    pub observations: bool,
    pub terrain_intel: bool,
    pub placeable: bool,
    pub player_roster: bool,
    pub own_veterancy: bool,
    pub map_knowledge: bool,
    pub public_visuals: bool,
    pub strategic_movement: bool,
    pub native_paths: bool,
}

// Per projection, never across seats or steps. Hidden reservations and
// unobserved units cannot remove entries from a public placement index.
#[derive(Default)]
pub(crate) struct PlacementSight {
    cells: std::collections::HashSet<Cell>,
    occupants: OccupancyGrid,
    raw: RawCellOccupationGrid,
}

impl PlacementSight {
    fn sample(&mut self, checks: &Checks, (x, y): Cell) {
        if !self.cells.insert((x, y)) { return; }
        let sim = checks.sim;
        let Some(cell) = sim.occupancy().get(x, y) else { return };
        for item in cell.iter_layer(MovementLayer::Ground) {
            let id = item.entity_id;
            let Some(e) = sim.entities().get(id) else { continue };
            if e.owner() != checks.owner
                && !crate::contacts::visible_occupant(sim, checks.rules, checks.owner, id) {
                continue;
            }
            self.occupants.add(x, y, id, MovementLayer::Ground, item.sub_cell,
                CellListInsertion::from_category(e.category()));
        }
    }
}

fn near(e: &GameEntity, (x, y): Cell) -> bool {
    e.position.rx().abs_diff(x).max(e.position.ry().abs_diff(y)) <= 5
}

impl<'a> Checks<'a> {
    pub fn superweapon_options(&self, ext: Extensions) -> Vec<(&'a str, bool)> {
        use vera20k_core::{rules::superweapon_type::SuperWeaponKind as K, sim::superweapon};
        let paid = ext.paid_superweapons && self.rules.ares();
        if paid && let Some(pending) = self.sim.paid_super_weapon_selection(self.owner) {
            let code = self.sim.resolve(pending.destination);
            return vec![(code, false)];
        }
        let mut offers: Vec<_> =
            superweapon::superweapon_views_for_owner(self.sim, self.rules, &self.owner)
                .into_iter()
                .filter_map(|v| {
                    let sw = self.rules.super_weapon(self.sim.resolve(v.type_id))?;
                    let instance = self.sim.super_weapons().get(&self.owner)?.get(&v.type_id)?;
                    (v.can_fire
                        && instance.is_active()
                        && instance.charge_start_tick() != -1
                        && v.is_online
                        && v.can_afford
                        && !v.constraints_blocked
                        && v.ares_refusal.is_none()
                        && v.ares_show_cameo
                        && !v.use_ai_targeting
                        && (!sw.kind.is_extension() || paid)
                        && sw.kind != K::ChronoWarp
                        && (!sw.pre_click
                            || sw.kind == K::ChronoSphere
                                && !self.rules.ares()
                                && ext.chrono.is_none()
                            || paid
                                && self
                                    .sim
                                    .next_paid_super_weapon_selection(
                                        self.rules, self.owner, v.type_id,
                                    )
                                    .is_some())
                        && !sw.post_click
                        && (superweapon::financial_type(self.rules, sw).money_amount == 0 || paid))
                        .then_some((
                            sw.id.as_str(),
                            sw.action
                                .as_deref()
                                .is_none_or(|name| name.eq_ignore_ascii_case("None")),
                        ))
                })
                .collect();
        if let Some((source, cell)) = ext.chrono
            && self.sim.arena_confirmed_chrono_source(self.owner, source) == Some(cell)
            && let Some(code) = self
                .rules
                .super_weapon_order
                .get(superweapon::CHRONO_WARP_SELECTION_INDEX)
            && let Some(warp) = self.rules.super_weapon(code)
            && warp.kind == K::ChronoWarp
            && warp.post_click
            && superweapon::pre_dependent(self.rules, warp)
                .is_some_and(|(name, _)| name == self.sim.resolve(source))
            && self.sim.interner().get(code).is_some_and(|id| {
                self.sim
                    .super_weapons()
                    .get(&self.owner)
                    .is_some_and(|weapons| weapons.contains_key(&id))
            })
        {
            offers.push((warp.id.as_str(), false));
        }
        offers
    }

    fn superweapon_command(&self, order: &Order, ext: Extensions) -> Option<Command> {
        use vera20k_core::rules::superweapon_type::SuperWeaponKind as K;
        let code = order.superweapon.as_deref()?;
        if !ext.superweapons {
            return None;
        }
        let (_, no_target) = self
            .superweapon_options(ext)
            .into_iter()
            .find(|(id, _)| *id == code)?;
        let sw = self.rules.super_weapon(code)?;
        let sw_type_id = self.sim.interner().get(code)?;
        let cell @ (target_rx, target_ry) = order.cell()?;
        if order.subject != 0
            || if no_target {
                cell != (0, 0)
            } else {
                !self.playfield(target_rx.into(), target_ry.into())
            }
        {
            return None;
        }
        if sw.kind == K::ForceShield
            && (!self.visible_cell(cell) || !self.sim.arena_force_shield_cell(self.owner, cell))
        {
            return None;
        }
        if (sw.kind == K::ChronoSphere || sw.kind == K::ChronoWarp)
            && !(-1..=1).all(|dx| {
                (-1..=1).all(|dy| {
                    target_rx
                        .checked_add_signed(dx)
                        .zip(target_ry.checked_add_signed(dy))
                        .is_some_and(|c| self.playfield(c.0.into(), c.1.into()))
                })
            })
        {
            return None;
        }
        self.sim
            .super_weapon_target_check(self.rules, self.owner, sw_type_id, cell, false)
            .ok()?;
        if ext.paid_superweapons && self.rules.ares() {
            if let Some(selection) = self
                .sim
                .paid_super_weapon_selection(self.owner)
                .filter(|p| p.destination == sw_type_id)
            {
                return Some(Command::CompletePaidSuperWeapon {
                    selection,
                    target_rx,
                    target_ry,
                });
            }
            if let Some(selection) = self
                .sim
                .next_paid_super_weapon_selection(self.rules, self.owner, sw_type_id)
            {
                return Some(Command::BeginPaidSuperWeapon {
                    selection,
                    target_rx,
                    target_ry,
                });
            }
        }
        Some(Command::LaunchSuperWeapon {
            sw_type_id,
            target_rx,
            target_ry,
        })
    }

    pub fn actor(&self, id: u64) -> Option<(&'a GameEntity, &'a ObjectType)> {
        let e = self.sim.entities().get(id)?;
        let ty = vera20k_core::sim::world::entity_object_type(self.sim.interner(), e, self.rules)?;
        (e.owner() == self.owner
            && in_world(self.sim, id, e)
            && e.category() != EntityCategory::Structure
            && !ty.invisible_in_game
            && ty.selectable
            && !ty.spawned
            && !e.unit_deploying()
            && !e.is_mission_only()
            && !self.sim.entities().berserk_is_active(id)
            && !self.sim.entities().is_under_emp(id)
            && !is_offline(self.sim, id)
            && !is_warped_out(self.sim, id)
            && !e.is_warping_in()
            && e.bunker.link().installed_in().is_none())
        .then_some((e, ty))
    }

    pub fn playfield(&self, x: i32, y: i32) -> bool {
        policy::in_wire_bounds(x, y)
            && self.sim.effective_shared_cell_dummy().detached(|| {
                cell_is_in_playfield_height_aware(
                    (x, y),
                    self.sim.playfield_bounds(),
                    self.sim.resolved_terrain(),
                )
            })
    }

    pub fn visible_cell(&self, (x, y): Cell) -> bool {
        crate::contacts::visible_ground(self.sim, self.owner, x, y)
            && self.playfield(x.into(), y.into())
    }

    fn own_building(&self, id: u64) -> Option<(&'a GameEntity, &'a ObjectType)> {
        let building = self.sim.entities().get(id)?;
        let ty = vera20k_core::sim::world::entity_object_type(self.sim.interner(), building, self.rules)?;
        (building.category() == EntityCategory::Structure
            && building.owner() == self.owner
            && in_world(self.sim, id, building)
            && !ty.invisible_in_game
            && !Self::selling(self.sim, id))
        .then_some((building, ty))
    }

    pub fn capability(&self, id: u64, kind: Kind) -> bool {
        match kind {
            Kind::TurretFire => self.manual_turret(id).is_some_and(|(_, ty)| self.ground_weapons(ty).next().is_some()),
            Kind::SetRally => self.own_building(id).is_some_and(|(_, ty)| {
                !ty.construction_yard
                    && self.sim.local_takes_rally_point(id, self.owner, self.rules)
            }),
            Kind::PrimaryFactory => {
                self.own_building(id).is_some_and(|(building, _)| {
                    !building.in_construction_bstate()
                        && mission_matches(self.sim, id, |mission| {
                            ![
                                mission.current().known(),
                                mission.queued().known(),
                            ]
                            .contains(&Some(MissionType::Construction))
                        })
                }) && production::can_select_factory_primary(self.sim.entities(), self.sim.interner(), self.sim.production(), self.rules, id)
            }
            Kind::PowerToggle => {
                self.rules.ares()
                    && self.rules.ares_toggle_power_allowed()
                    && self.own_building(id).is_some_and(|(_, ty)| {
                        !ty.firestorm_wall
                            && !ty.is_1x1_with_undeploy()
                            && ty.can_toggle_power()
                            && !is_warped_out(self.sim, id)
                            && !self.sim.entities().is_under_emp(id)
                            && self.sim.object_is_selectable(id, self.rules)
                    })
            }
            Kind::SetArchive => self.own_building(id).is_some_and(|(_, ty)| {
                !ty.construction_yard
                    && !self.sim.local_takes_rally_point(id, self.owner, self.rules)
            }),
            _ => self.actor(id).is_some_and(|(e, ty)| {
                let control = self.sim.arena_control_projection(self.owner);
                self.sim
                    .local_techno_controllable_with(&control, id, self.rules)
                    && self.actor_supports(id, e, ty, kind)
            }),
        }
    }

    fn actor_supports(&self, id: u64, e: &GameEntity, ty: &ObjectType, kind: Kind) -> bool {
        match kind {
            Kind::Stop | Kind::Move | Kind::March | Kind::MoveTarget | Kind::Enter => true,
            Kind::MarchPath | Kind::AttackMarchPath => {
                self.sim
                    .planning_selection_refusal(&[id], Some(self.rules))
                    .is_none()
                    && self.sim.planning_selection_has_capacity(self.owner, &[id])
                    && (kind == Kind::MarchPath || self.can_attack_move(id))
            }
            Kind::FireGround => self.role(e, ty) == Role::Combat && !ty.no_manual_fire()
                && !self.repair_mode(e, ty) && self.ground_weapons(ty).next().is_some(),
            Kind::Board => matches!(e.category(), EntityCategory::Infantry | EntityCategory::Unit),
            Kind::Recycle => self.sim.arena_recycle_allowed(id),
            Kind::Scatter => e.seldom.tether.partner().is_none(),
            Kind::Guard | Kind::GuardCell | Kind::GuardTarget => {
                e.category() != EntityCategory::Aircraft
            }
            Kind::AttackMove | Kind::AttackMarch | Kind::AttackMoveTarget => self.can_attack_move(id),
            Kind::Garrison => ty.occupier && !ty.engineer && !ty.agent,
            Kind::PlantC4 => ty.c4 && !e.is_deployed(),
            _ => false,
        }
    }

    pub fn actor_capabilities(&self, id: u64, ext: Extensions) -> Vec<Kind> {
        if let Some((e, ty)) = self.actor(id) {
            let control = self.sim.arena_control_projection(self.owner);
            if !self
                .sim
                .local_techno_controllable_with(&control, id, self.rules)
            {
                return Vec::new();
            }
            Kind::PARAMETERIZED
                .iter()
                .copied()
                .filter(|&kind| (!kind.march() || ext.strategic_movement)
                    && (kind != Kind::FireGround || ext.map_knowledge && ext.terrain_intel)
                    && (kind != Kind::Board || ext.unit_state)
                    && (!kind.path() || ext.native_paths)
                    && self.actor_supports(id, e, ty, kind))
                .collect()
        } else {
            Kind::BUILDING_PARAMETERS
                .iter()
                .copied()
                .filter(|&kind| {
                    (kind != Kind::TurretFire || ext.map_knowledge && ext.terrain_intel)
                        && (kind != Kind::PowerToggle || ext.power_toggle)
                        && (kind != Kind::SetArchive || ext.set_archive)
                        && self.capability(id, kind)
                })
                .collect()
        }
    }

    fn action(&self, actor: u64, target: TargetKind, force: bool) -> ArenaAction {
        self.sim
            .arena_action_for(self.owner, actor, target, force, self.rules)
    }

    pub fn can_attack_move(&self, id: u64) -> bool {
        self.sim.techno_can_attack_move(id, self.rules)
    }

    pub fn role(&self, e: &GameEntity, ty: &ObjectType) -> Role {
        policy::classify_role(
            ty.engineer,
            ty.agent,
            ty.infiltrate,
            combat_weapon::is_armed(e, ty, self.sim.entities(), self.rules, self.sim.interner()),
        )
    }

    pub fn repair_mode(&self, e: &GameEntity, ty: &ObjectType) -> bool {
        ty.id == "FV"
            && e.passenger_role()
                .cargo()
                .and_then(|cargo| cargo.passengers().first())
                .and_then(|&id| self.sim.entities().get(id))
                .is_some_and(|rider| {
                    rider.owner() == e.owner()
                        && rider.category() == EntityCategory::Infantry
                        && vera20k_core::sim::world::entity_object_type(self.sim.interner(), rider, self.rules)
                            .is_some_and(|t| t.engineer)
                })
    }

    fn selling(sim: &Simulation, id: u64) -> bool {
        mission_matches(sim, id, |mission| {
            [mission.current().known(), mission.queued().known()]
                .contains(&Some(MissionType::Selling))
        })
    }

    fn building_command(&self, order: &Order) -> Option<Command> {
        let id = order.subject;
        let (building, ty) = self.own_building(id)?;
        if order.arg1 != 0 || order.arg2 != 0 {
            return None;
        }
        match order.kind {
            Kind::PrimaryFactory if self.capability(id, order.kind) => {
                Some(Command::TogglePrimaryFactory { entity_id: id })
            }
            Kind::PowerToggle if self.capability(id, order.kind) => {
                Some(Command::SetBuildingOnLine {
                    entity_id: id,
                    on: !building.building_online(),
                })
            }
            Kind::Unload
                if building.bunker.occupant().is_some_and(|occupant| {
                    self.sim
                        .entities()
                        .get(occupant)
                        .is_some_and(|e| e.owner() == self.owner)
                }) =>
            {
                Some(Command::EjectBunker { bunker_id: id })
            }
            // Stopping requires no cash or power. Validate the current state
            // before using the engine's toggle, never invert an idle building.
            Kind::StopRepair
                if building.building.repairing.is_on()
                    && production::player_repair_type_admits(self.sim.entities(), self.sim.interner(), self.rules, id) =>
            {
                Some(Command::ToggleRepair { entity_id: id })
            }
            Kind::Repair
                if !building.building.repairing.is_on()
                    && health_current(self.sim, id).is_some_and(|hp| hp < ty.strength)
                    && production::can_repair_building(self.sim.entities(), self.sim.interner(), self.rules, id) =>
            {
                Some(Command::ToggleRepair { entity_id: id })
            }
            Kind::Undeploy if self.sim.arena_can_undeploy(id, self.rules) => {
                Some(Command::UndeployBuilding { entity_id: id })
            }
            Kind::Sell
                if policy::allows_sale(true, ty.unsellable, false)
                    && production::can_sell_building(self.sim, self.rules, id) =>
            {
                Some(Command::SellBuilding { entity_id: id })
            }
            _ => None,
        }
    }

    fn target_command(&self, order: &Order, e: &GameEntity, ty: &ObjectType) -> Option<Command> {
        let (actor, target) = (order.subject, order.arg1);
        if actor == target || order.arg2 != 0 {
            return None;
        }
        let object = self.sim.entities().get(target)?;
        let kind = vera20k_core::sim::world::entity_object_type(self.sim.interner(), object, self.rules)?;
        let cell = (object.position.rx(), object.position.ry());
        if (order.kind == Kind::ForceTarget && !near(e, cell)) || !self.visible_cell(cell) {
            return None;
        }
        let building = object.category() == EntityCategory::Structure;
        let relation = if object.owner() == self.owner {
            if !in_world(self.sim, target, object) || kind.invisible_in_game {
                return None;
            }
            Relation::Own
        } else {
            visible_contact(self.sim, self.rules, self.owner, target)?.1
        };
        let damaged = health_current(self.sim, target).is_some_and(|hp| hp < kind.strength);
        let object_target = TargetKind::Entity(target);
        if order.kind != Kind::Board && Kind::PARAMETERIZED.contains(&order.kind) {
            if !self.capability(actor, order.kind) {
                return None;
            }
            let control = self.sim.arena_control_projection(self.owner);
            let entry = || {
                self.sim.effective_shared_cell_dummy().detached(|| {
                    self.sim.entry_click_action_with(
                        &control,
                        actor,
                        target,
                        EntryBaseAction::Select,
                        self.rules,
                    )
                })
            };
            return match order.kind {
                Kind::GuardTarget if matches!(relation, Relation::Own | Relation::Ally) => {
                    Some(Command::Guard {
                        entity_id: actor,
                        target: Some(object_target),
                    })
                }
                Kind::MoveTarget => {
                    if !policy::allows_move(
                        cell.0.into(),
                        cell.1.into(),
                        ty.deploys_into.is_some(),
                        |x, y| self.playfield(x, y),
                    ) {
                        return None;
                    }
                    let destination = self
                        .sim
                        .effective_shared_cell_dummy()
                        .detached(|| {
                            self.sim.object_move_click_with(
                                &control,
                                self.owner,
                                actor,
                                target,
                                MoveAction::Move,
                                false,
                                self.rules,
                            )
                        })
                        .ok()??;
                    Some(match destination {
                        TargetKind::Entity(target_id) => Command::MoveToObject {
                            entity_id: actor,
                            target_id,
                        },
                        TargetKind::Cell(target_rx, target_ry) => {
                            if !self.visible_cell((target_rx, target_ry))
                                || !policy::allows_move(
                                    target_rx.into(),
                                    target_ry.into(),
                                    ty.deploys_into.is_some(),
                                    |x, y| self.playfield(x, y),
                                )
                            {
                                return None;
                            }
                            Command::Move {
                                entity_id: actor,
                                target_rx,
                                target_ry,
                            }
                        }
                    })
                }
                Kind::AttackMoveTarget
                    if relation == Relation::Enemy
                        && matches!(
                            self.action(actor, object_target, false),
                            ArenaAction::Attack { .. }
                        ) =>
                {
                    Some(Command::AttackMove {
                        entity_id: actor,
                        target: Some(object_target),
                        destination: None,
                    })
                }
                Kind::Enter
                    if building
                        && relation == Relation::Own
                        && !Self::selling(self.sim, target)
                        && (entry() == Some(EntryClickAction::Enter)
                            || self.sim.effective_shared_cell_dummy().detached(|| {
                                self.sim
                                    .arena_aircraft_can_return(actor, target, self.rules)
                            })) =>
                {
                    Some(Command::clicked_mission(
                        actor,
                        MissionType::Enter,
                        object_target,
                    ))
                }
                Kind::Recycle
                    if building
                        && relation == Relation::Own
                        && kind.grinding
                        && self.sim.arena_recycle_allowed(actor)
                        && !Self::selling(self.sim, target)
                        && entry() == Some(EntryClickAction::Grind) =>
                {
                    Some(Command::clicked_mission(
                        actor,
                        MissionType::Eaten,
                        object_target,
                    ))
                }
                Kind::Garrison
                    if building
                        && matches!(relation, Relation::Own | Relation::Neutral)
                        && kind.can_be_occupied
                        && !Self::selling(self.sim, target)
                        && self.sim.effective_shared_cell_dummy().detached(|| {
                            self.sim.can_enter_transport(self.rules, actor, target)
                        }) =>
                {
                    Some(Command::CaptureBuilding {
                        engineer_id: actor,
                        target_building_id: target,
                    })
                }
                Kind::PlantC4
                    if building
                        && relation == Relation::Enemy
                        && kind.legal_target
                        && kind.can_c4
                        && !kind.is_1x1_with_undeploy()
                        && !Self::selling(self.sim, target)
                        && !vera20k_core::sim::superweapon::invulnerability::is_invulnerable(
                            object.invulnerability(),
                            self.sim.session().binary_frame(),
                        ) =>
                {
                    Some(Command::PlantC4 {
                        attacker_id: actor,
                        target_building_id: target,
                    })
                }
                _ => None,
            };
        }
        if order.kind == Kind::Board {
            return (relation == Relation::Own
                && matches!(
                    object.category(),
                    EntityCategory::Unit | EntityCategory::Aircraft
                )
                && kind.passengers > 0
                && self.actor(target).is_some()
                && policy::allows_board(
                    relation,
                    true,
                    true,
                    self.action(actor, object_target, false) == ArenaAction::Board,
                ))
            .then(|| Command::clicked_mission(actor, MissionType::Enter, object_target));
        }
        if order.kind == Kind::RepairVehicle {
            return (relation == Relation::Own
                && object.category() == EntityCategory::Unit
                && damaged
                && self.repair_mode(e, ty)
                && policy::allows_vehicle_repair(
                    relation,
                    true,
                    true,
                    damaged,
                    true,
                    self.action(actor, object_target, false) == ArenaAction::RepairVehicle,
                ))
            .then_some(Command::Attack {
                attacker_id: actor,
                target_id: target,
            });
        }

        let (policy_action, expected, role) = match order.kind {
            Kind::Attack => (TargetAction::Attack, None, Role::Combat),
            Kind::ForceTarget => (TargetAction::ForceAttack, None, Role::Combat),
            Kind::Capture => (
                TargetAction::Capture,
                Some(ArenaAction::Capture),
                Role::Engineer,
            ),
            Kind::Infiltrate => (
                TargetAction::Infiltrate,
                Some(ArenaAction::Infiltrate),
                Role::Spy,
            ),
            Kind::EngineerRepair => (
                TargetAction::Repair,
                Some(ArenaAction::EngineerRepair),
                Role::Engineer,
            ),
            Kind::Disguise => (
                TargetAction::Disguise,
                Some(ArenaAction::Disguise),
                Role::Spy,
            ),
            _ => return None,
        };
        let facts = TargetFacts {
            relation,
            visible: true,
            building,
            infantry: object.category() == EntityCategory::Infantry,
            capturable: kind.capturable && !kind.bridge_repair_hut,
            spyable: kind.spyable && !kind.bridge_repair_hut,
            damaged: damaged && !kind.bridge_repair_hut,
            selling: building && Self::selling(self.sim, target),
        };
        let force = order.kind == Kind::ForceTarget;
        if order.kind == Kind::Capture && (facts.selling || is_warped_out(self.sim, target)) {
            return None;
        }
        if self.role(e, ty) != role
            || !policy::allows_target(policy_action, role, facts, false)
            || (force
                && (relation == Relation::Own && !building && self.actor(target).is_none()
                    || relation == Relation::Enemy
                        && !static_fire::disguise_capable(kind)
                        && matches!(
                            self.action(actor, object_target, false),
                            ArenaAction::Attack { .. }
                        )))
            || (order.kind == Kind::Disguise
                && e.disguise_state().is_some_and(|d| {
                    d.is_disguised()
                        && !policy::needs_disguise(
                            d.type_id() == Some(object.type_ref()),
                            d.house() == Some(object.owner()),
                        )
                }))
        {
            return None;
        }
        let action = self.action(actor, object_target, force);
        if let Some(expected) = expected {
            if action != expected {
                return None;
            }
        } else if !matches!(action, ArenaAction::Attack { temporal } if policy::allows_target(policy_action, role, facts, temporal))
        {
            return None;
        }
        Some(match order.kind {
            Kind::Capture | Kind::Infiltrate | Kind::EngineerRepair => Command::CaptureBuilding {
                engineer_id: actor,
                target_building_id: target,
            },
            _ => Command::Attack {
                attacker_id: actor,
                target_id: target,
            },
        })
    }

    fn foundation_visible(&self, ty: &ObjectType, (x, y): Cell) -> bool {
        ty.foundation.cell_offsets().all(|(dx, dy)| {
            x.checked_add_signed(dx)
                .zip(y.checked_add_signed(dy))
                .is_some_and(|cell| self.visible_cell(cell))
        })
    }

    pub(crate) fn can_place(&self, ty: &ObjectType, (x, y): Cell, lifted: Option<&LiftedUnit>) -> bool {
        self.place_in_sight(ty, (x, y), lifted, &mut PlacementSight::default())
    }

    pub(crate) fn place_in_sight(&self, ty: &ObjectType, (x, y): Cell,
        lifted: Option<&LiftedUnit>, sight: &mut PlacementSight) -> bool {
        if !self.foundation_visible(ty, (x, y)) { return false; }
        for (dx, dy) in ty.foundation.cell_offsets() {
            sight.sample(self, (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy)));
        }
        let cells = self.sim.resolved_terrain().map(NativeCellQuery::isolated);
        self.sim.effective_shared_cell_dummy().detached(|| {
            can_place_building_at(
                self.sim.playfield_bounds(),
                self.sim.object_placement_scope_depth(),
                &sight.occupants,
                &sight.raw,
                self.sim.entities(),
                self.sim.interner(),
                self.sim.terrain_objects(),
                self.sim.session(),
                self.sim.debug_tools(),
                self.sim.houses(),
                self.sim.resolved_terrain(),
                self.sim.overlay_grid(),
                self.rules,
                Some(self.rules.overlay_registry()),
                ty,
                (x as i16, y as i16),
                lifted.is_none().then_some(self.owner),
                cells.as_ref(),
                lifted,
            )
        })
    }

    fn deploy(&self, id: u64, e: &GameEntity, ty: &ObjectType) -> Option<Command> {
        if mission_matches(self.sim, id, |mission| {
            [mission.current().known(), mission.queued().known()]
                .contains(&Some(MissionType::Unload))
        }) {
            return None;
        }
        let (x, y) = (e.position.rx(), e.position.ry());
        if !self.sim.can_deploy_slash_unload(id, self.rules) {
            return None;
        }
        match e.category() {
            EntityCategory::Unit if ty.deploys_into.is_some() => {
                let yard = self.rules.object(ty.deploys_into.as_deref()?)?;
                // Match VERA's deploy_origin_from_unit_cell, including small
                // DeploysInto foundations that stay at the unit's own cell.
                let (width, height) = yard.foundation.dimensions();
                let shift = u16::from(width > 2 || height > 2);
                let origin = (x.checked_sub(shift)?, y.checked_sub(shift)?);
                let bounds = self.sim.playfield_bounds()?;
                if !policy::allows_move(x.into(), y.into(), true, |x, y|
                    bounds.contains_geometry_packed(x, y)) { return None; }
                let possible = if self.foundation_visible(yard, origin) {
                    self.can_place(yard, origin, Some(&LiftedUnit::of(self.sim, id)))
                } else {
                    // A self-deploy is a fixed-site attempt. A dark corner must
                    // not remove the action based on hidden terrain or enemies.
                    yard.foundation.cell_offsets().all(|(dx,dy)| {
                        let p = (origin.0.wrapping_add_signed(dx), origin.1.wrapping_add_signed(dy));
                        self.sim.occupancy().get(p.0, p.1).is_none_or(|cell|
                            cell.iter_layer(MovementLayer::Ground).all(|o| o.entity_id == id ||
                                self.sim.entities().get(o.entity_id).is_none_or(|e| e.owner() != self.owner)))
                    })
                };
                possible.then_some(Command::DeployMcv { entity_id: id })
            }
            EntityCategory::Unit
                if ty.is_simple_deployer
                    || vera20k_core::sim::deploy::unit_fires_on_deploy(self.sim.interner(), e, self.rules) =>
            {
                Some(Command::DeployMcv { entity_id: id })
            }
            EntityCategory::Infantry if ty.deploy_fire => {
                Some(Command::ToggleInfantryDeploy { entity_id: id })
            }
            _ => None,
        }
    }

    fn product_command(&self, order: &Order) -> Option<Command> {
        let (code, lane) = order.product.as_ref()?;
        let type_id = self.sim.interner().get(code)?;
        let ty = self.rules.object(code)?;
        if order.subject != 0 || code != &ty.id || *lane != production::category_for_object(ty) {
            return None;
        }
        let factory = factory(self.sim, self.owner, *lane);
        let name = self.sim.resolve(self.owner);
        match order.kind {
            Kind::Produce if order.arg1 == 0 && order.arg2 == 0 => {
                let is_building = is_building(*lane);
                if is_building && factory.as_ref().is_some_and(|f| f.object.is_some()) {
                    return None;
                }
                // Core maps a same-type PRODUCE on a suspended head to a
                // resume rather than a queue append. Only `resume` may do it.
                if factory.is_some_and(|f| {
                    f.suspended && f.object.is_some_and(|head| head.type_id == type_id)
                }) {
                    return None;
                }
                let buildable = production::can_build(
                    self.sim.entities(),
                    self.sim.interner(),
                    self.sim.type_tech_levels(),
                    self.sim.production(),
                    self.sim.session(),
                    self.sim.debug_tools(),
                    self.sim.houses(),
                    self.sim.trigger_runtime(),
                    self.sim.ext_modules(),
                    self.rules,
                    self.owner,
                    ty,
                    false,
                    !is_building,
                ) == CanBuild::Yes
                    && {
                        let types = [production::BuildTypeId::new(
                            type_id,
                            production::category_for_object(ty).object_category(),
                        )];
                        production::build_options_for_types(self.sim, self.rules, name, types)
                            .iter()
                            .any(|b| b.enabled && b.queue_category == *lane)
                    };
                buildable.then_some(Command::QueueProduction { type_id })
            }
            Kind::Cancel if order.arg1 == 0 && order.arg2 == 0 => {
                let f = factory?;
                (f.object.is_some_and(|o| o.type_id == type_id)
                    || f.queue.iter().any(|o| o.type_id == type_id))
                .then_some(Command::CancelProductionByType {
                    type_id,
                    all: false,
                })
            }
            Kind::Hold | Kind::Resume if order.arg1 == 0 && order.arg2 == 0 => {
                let f = factory?;
                if f.object?.type_id != type_id {
                    return None;
                }
                match (order.kind, f.pause_reason()) {
                    (Kind::Hold, None | Some(FactoryPauseReason::OutOfFunds)) => {
                        Some(Command::SuspendProduction { category: *lane })
                    }
                    (Kind::Resume, Some(FactoryPauseReason::Manual)) => {
                        Some(Command::QueueProduction { type_id })
                    }
                    _ => None,
                }
            }
            Kind::Place if is_building(*lane) => {
                let (rx, ry) = order.cell()?;
                let ready = factory?.complete_object()?.type_id == type_id;
                (ready
                    && (rx, ry) != (0, 0)
                    && self.can_place(ty, (rx, ry), None)
                    && self.sim.is_within_build_area(self.rules, name, ty, rx, ry))
                .then_some(Command::PlaceReadyBuilding { type_id, rx, ry })
            }
            _ => None,
        }
    }

    pub fn validate(&self, order: &Order) -> Option<Command> {
        self.validate_with(order, Extensions::default())
    }

    pub fn validate_with(&self, order: &Order, ext: Extensions) -> Option<Command> {
        // A multi-leg request may never silently shrink into a single click.
        if order.kind.path() || !order.waypoints.is_empty() {
            return None;
        }
        let scope = order.kind.scope();
        if scope == Scope::SuperWeapon {
            return self.superweapon_command(order, ext);
        }
        if order.superweapon.is_some() {
            return None;
        }
        if order.kind == Kind::Surrender {
            return (ext.surrender && order.subject == 0 && order.arg1 == 0 && order.arg2 == 0
                && order.product.is_none()
                && self.sim.houses().get(&self.owner).is_some_and(|h| !h.is_defeated() && !h.has_lost()))
                .then_some(Command::Destruct);
        }
        if order.kind == Kind::PowerToggle && !ext.power_toggle {
            return None;
        }
        if order.kind == Kind::SetArchive {
            let target = self.sim.entities().get(order.arg1)?;
            return (ext.set_archive
                && order.arg2 == 0
                && order.subject != order.arg1
                && self.capability(order.subject, order.kind)
                && in_world(self.sim, order.arg1, target)
                && self.visible_cell((target.position.rx(), target.position.ry()))
                && (target.owner() == self.owner
                    || visible_contact(self.sim, self.rules, self.owner, order.arg1).is_some()))
            .then_some(Command::ArchiveObject {
                entity_id: order.subject,
                target_id: order.arg1,
            });
        }
        if matches!(scope, Scope::Product | Scope::Placement) {
            return self.product_command(order);
        }
        if order.product.is_some() {
            return None;
        }
        if matches!(order.kind, Kind::Attack | Kind::ForceTarget | Kind::ForceCell)
            && self.sim.entities().get(order.subject).is_some_and(|e| e.category() == EntityCategory::Structure)
        {
            return self.static_fire(order);
        }
        if scope == Scope::Building
            || order.kind == Kind::Unload && self.own_building(order.subject).is_some()
        {
            return self.building_command(order);
        }
        let id = order.subject;
        if matches!(order.kind, Kind::TurretFire | Kind::FireGround) {
            if !ext.map_knowledge || !ext.terrain_intel { return None; }
            return self.direct_ground_fire(order);
        }
        if order.kind == Kind::SetRally {
            let cell = order.cell()?;
            if !self.capability(id, order.kind) || !self.playfield(cell.0.into(), cell.1.into()) {
                return None;
            }
            let (rx, ry) = self
                .sim
                .factory_rally_cell_input_with(
                    &self.sim.arena_control_projection(self.owner),
                    id,
                    cell,
                    self.rules,
                )
                .ok()??;
            return Some(Command::SetRally {
                rx,
                ry,
                producer_ids: vec![id],
            });
        }
        if order.kind == Kind::SellWall {
            let (x, y) = order.cell()?;
            let wall = self.sim.overlay_grid()?.cell(x, y);
            let ty = self.rules.overlay_registry().flags(wall.overlay_id?)?;
            return (id == 0
                && self.visible_cell((x, y))
                && wall.wall_owner == Some(self.owner)
                && ty.wall
                && self
                    .rules
                    .first_building_type_for_overlay(
                        wall.overlay_id?,
                        self.rules.overlay_registry(),
                    )
                    .is_some_and(|ty| !ty.unsellable))
            .then_some(Command::SellWallAtCell {
                x: x as i16,
                y: y as i16,
            });
        }
        if order.kind == Kind::Detonate {
            let carrier = self.sim.entities().get(order.arg1)?;
            return (id == 0
                && order.arg2 == 0
                && in_world(self.sim, order.arg1, carrier)
                && self.visible_cell((carrier.position.rx(), carrier.position.ry()))
                && self.sim.bomb_detonate_action(order.arg1, self.rules))
            .then(|| {
                self.sim
                    .arena_detonate_record(self.owner, order.arg1)
                    .map(|record| Command::SynchronizedRecord { record })
            })?;
        }
        let (e, ty) = self.actor(id)?;
        if matches!(scope, Scope::Target | Scope::TransportTarget) {
            return self.target_command(order, e, ty);
        }
        match order.kind {
            Kind::Stop | Kind::Scatter | Kind::Guard
                if order.arg1 == 0 && order.arg2 == 0 && self.capability(id, order.kind) =>
            {
                Some(match order.kind {
                    Kind::Stop => Command::Stop { entity_id: id },
                    Kind::Scatter => Command::Scatter { entity_id: id },
                    _ => Command::Guard {
                        entity_id: id,
                        target: Some(TargetKind::Cell(e.position.rx(), e.position.ry())),
                    },
                })
            }
            Kind::GuardCell if self.capability(id, order.kind) => {
                let (x, y) = order.cell()?;
                self.visible_cell((x, y)).then_some(Command::Guard {
                    entity_id: id,
                    target: Some(TargetKind::Cell(x, y)),
                })
            }
            Kind::March | Kind::AttackMarch if self.march_request(order, ext) => {
                let goal = order.cell()?;
                let attack = order.kind == Kind::AttackMarch;
                let kind = if attack { Kind::AttackMove } else { Kind::Move };
                // Use the literal click for unseen destinations. Probing for
                // an adjacent passable cell here would disclose hidden terrain.
                let target = if ext.map_knowledge && !self.visible_cell(goal) {
                    goal
                } else {
                    self.march_destination(id, e, ty, kind, goal)?
                };
                Some(if attack {
                    Command::AttackMove {
                        entity_id: id,
                        target: None,
                        destination: Some(TargetKind::Cell(target.0, target.1)),
                    }
                } else {
                    Command::Move { entity_id: id, target_rx: target.0, target_ry: target.1 }
                })
            }
            Kind::Move | Kind::AttackMove | Kind::Harvest | Kind::ForceCell => {
                let cell @ (x, y) = order.cell()?;
                self.cell_command(order.kind, id, e, ty, cell)
                    .then(|| match order.kind {
                        Kind::Move => Command::Move {
                            entity_id: id,
                            target_rx: x,
                            target_ry: y,
                        },
                        Kind::AttackMove => Command::AttackMove {
                            entity_id: id,
                            target: None,
                            destination: Some(TargetKind::Cell(x, y)),
                        },
                        Kind::Harvest => Command::clicked_mission(
                            id,
                            MissionType::Harvest,
                            TargetKind::Cell(x, y),
                        ),
                        Kind::ForceCell => Command::ForceAttackCell {
                            attacker_id: id,
                            target_rx: x,
                            target_ry: y,
                        },
                        _ => unreachable!(),
                    })
            }
            Kind::Deploy if order.arg1 == 0 && order.arg2 == 0 => self.deploy(id, e, ty),
            Kind::Unload
                if order.arg1 == 0
                    && order.arg2 == 0
                    && ty.passengers > 0
                    && matches!(
                        e.category(),
                        EntityCategory::Unit | EntityCategory::Aircraft
                    ) =>
            {
                policy::allows_unload(
                    true,
                    !mission_matches(self.sim, id, |mission| {
                        [mission.current().known(), mission.queued().known()]
                            .contains(&Some(MissionType::Unload))
                    })
                        && self.playfield(e.position.rx().into(), e.position.ry().into()),
                    e.passenger_role().cargo().is_some_and(|c| c.count() != 0),
                    self.sim.can_deploy_slash_unload(id, self.rules),
                )
                .then_some(Command::UnloadPassengers { transport_id: id })
            }
            _ => None,
        }
    }

    pub fn march_request(&self, order: &Order, ext: Extensions) -> bool {
        ext.strategic_movement && order.kind.march() && !order.kind.path()
            && order.waypoints.is_empty() && self.capability(order.subject, order.kind)
            && order.cell().is_some_and(|cell| self.visible_cell(cell) ||
                (ext.map_knowledge && self.sim.playfield_bounds().is_some_and(|bounds|
                    bounds.contains_geometry_packed(cell.0.into(), cell.1.into()))))
    }

    fn march_destination(&self, id: u64, e: &GameEntity, ty: &ObjectType, kind: Kind, goal: Cell) -> Option<Cell> {
        if self.cell_command(kind, id, e, ty, goal) {
            return Some(goal);
        }
        // A sampled beach, bridge or occupied cell can reject the native
        // click for this locomotor. Look for a nearby visible landing cell.
        for radius in 1i16..=2 {
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if dx.abs().max(dy.abs()) != radius { continue; }
                    let Some(cell) = goal.0.checked_add_signed(dx).zip(goal.1.checked_add_signed(dy)) else { continue; };
                    if policy::in_wire_bounds(cell.0.into(), cell.1.into())
                        && self.cell_command(kind, id, e, ty, cell)
                    {
                        return Some(cell);
                    }
                }
            }
        }
        None
    }

    fn cell_command(
        &self,
        kind: Kind,
        id: u64,
        e: &GameEntity,
        ty: &ObjectType,
        cell: Cell,
    ) -> bool {
        self.cell_kinds(id, e, ty, cell, kind == Kind::ForceCell)
            .contains(&Some(kind))
    }

    pub fn cell_kinds(
        &self,
        id: u64,
        e: &GameEntity,
        ty: &ObjectType,
        cell @ (x, y): Cell,
        force: bool,
    ) -> [Option<Kind>; 3] {
        let mut kinds = [None; 3];
        if cell == (e.position.rx(), e.position.ry()) || !self.visible_cell(cell) {
            return kinds;
        }
        let target = TargetKind::Cell(x, y);
        match self.action(id, target, false) {
            ArenaAction::Move
                if policy::allows_move(
                    x.into(),
                    y.into(),
                    ty.deploys_into.is_some(),
                    |x, y| self.playfield(x, y),
                ) =>
            {
                kinds[0] = Some(Kind::Move);
                kinds[1] = self.can_attack_move(id).then_some(Kind::AttackMove);
            }
            ArenaAction::Harvest if near(e, cell) => kinds[0] = Some(Kind::Harvest),
            _ => {}
        }
        if force
            && near(e, cell)
            && let ArenaAction::Attack { temporal } = self.action(id, target, true)
            && policy::allows_force_ground(self.role(e, ty), true, temporal)
        {
            kinds[2] = Some(Kind::ForceCell);
        }
        kinds
    }

    pub fn nearby_cells(e: &GameEntity) -> impl Iterator<Item = Cell> + use<> {
        let (x, y) = (e.position.rx(), e.position.ry());
        let dirs = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ];
        [5, 3, 1]
            .into_iter()
            .flat_map(move |r| dirs.into_iter().map(move |(dx, dy)| (dx * r, dy * r)))
            .filter_map(move |(dx, dy)| x.checked_add_signed(dx).zip(y.checked_add_signed(dy)))
    }
}
