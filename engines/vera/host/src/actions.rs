use vera20k_core::{
    map::{entities::EntityCategory, resolved_terrain::NativeCellQuery},
    rules::{locomotor_type::SpeedType, object_type::ObjectType, ruleset::RuleSet},
    sim::{
        build_site::{LiftedUnit, can_place_building_at},
        cell_rect::cell_is_in_playfield_height_aware,
        combat::{TargetKind, combat_weapon, fire_error::FireError},
        command::Command,
        game_entity::GameEntity,
        intern::InternedId,
        mission::MissionType,
        pathfinding::passability::is_passable_for_zone,
        production::{self, CanBuild, FactoryView, ProductionCategory},
        world::{CellActionQuery, MoveAction, Simulation},
    },
};

use crate::{
    contacts::{in_world, visible_contact},
    launch::Cell,
    policy::{self, Relation, Role, TargetAction, TargetFacts},
};

pub const LANES: [ProductionCategory; 6] = [
    ProductionCategory::Building,
    ProductionCategory::Defense,
    ProductionCategory::Infantry,
    ProductionCategory::Vehicle,
    ProductionCategory::Aircraft,
    ProductionCategory::Ship,
];
pub const MOBILE_LANES: &[ProductionCategory] = LANES.split_at(2).1;

pub const fn lane_name(lane: ProductionCategory) -> &'static str {
    match lane {
        ProductionCategory::Building => "building",
        ProductionCategory::Defense => "defense",
        ProductionCategory::Infantry => "infantry",
        ProductionCategory::Vehicle => "vehicle",
        ProductionCategory::Aircraft => "aircraft",
        ProductionCategory::Ship => "naval",
    }
}

pub const fn is_building(lane: ProductionCategory) -> bool {
    matches!(
        lane,
        ProductionCategory::Building | ProductionCategory::Defense
    )
}

pub fn factory(
    sim: &Simulation,
    owner: InternedId,
    lane: ProductionCategory,
) -> Option<FactoryView<'_>> {
    sim.production().factories().view(owner, lane)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    AttackMove,
    Attack,
    Deploy,
    Produce,
    Cancel,
    Place,
}

impl Kind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::AttackMove => "attack_move",
            Self::Attack => "attack",
            Self::Deploy => "deploy",
            Self::Produce => "produce",
            Self::Cancel => "cancel",
            Self::Place => "place",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub kind: Kind,
    pub subject: u64,
    pub arg1: u64,
    pub arg2: u64,
    pub product: Option<(String, ProductionCategory)>,
}

impl Order {
    pub fn actor(kind: Kind, subject: u64, arg1: u64, arg2: u64) -> Self {
        Self {
            kind,
            subject,
            arg1,
            arg2,
            product: None,
        }
    }

    pub fn product(kind: Kind, ty: &str, lane: ProductionCategory, (x, y): Cell) -> Self {
        Self {
            kind,
            subject: 0,
            arg1: x.into(),
            arg2: y.into(),
            product: Some((ty.into(), lane)),
        }
    }

    pub fn cell(&self) -> Option<Cell> {
        let x = u16::try_from(self.arg1).ok()?;
        let y = u16::try_from(self.arg2).ok()?;
        policy::in_wire_bounds(x.into(), y.into()).then_some((x, y))
    }
}

pub struct Checks<'a> {
    pub sim: &'a Simulation,
    pub rules: &'a RuleSet,
    pub owner: InternedId,
}

impl<'a> Checks<'a> {
    pub fn actor(&self, id: u64) -> Option<(&'a GameEntity, &'a ObjectType)> {
        let e = self.sim.entities().get(id)?;
        let ty = self.sim.entity_object_type(e, self.rules)?;
        (e.owner() == self.owner
            && in_world(e)
            && e.category() != EntityCategory::Structure
            && ty.selectable
            && !ty.spawned
            && !e.unit_deploying()
            && !e.is_mission_only()
            && !e.berserk.is_active()
            && !e.is_under_emp()
            && !e.deactivated.is_offline()
            && !e.is_warped_out()
            && !e.is_warping_in()
            && e.bunker.link().installed_in().is_none())
        .then_some((e, ty))
    }

    pub fn playfield(&self, x: i32, y: i32) -> bool {
        policy::in_wire_bounds(x, y)
            && cell_is_in_playfield_height_aware(
                (x, y),
                self.sim.playfield_bounds(),
                self.sim.resolved_terrain(),
            )
    }

    pub fn visible_cell(&self, (x, y): Cell) -> bool {
        self.sim.fog().is_cell_visible(self.owner, x, y) && self.playfield(x.into(), y.into())
    }

    fn can_move(&self, id: u64, e: &GameEntity, ty: &ObjectType, (x, y): Cell) -> bool {
        let distance = e.position.rx().abs_diff(x).max(e.position.ry().abs_diff(y));
        (1..=5).contains(&distance)
            && self.sim.fog().is_cell_visible(self.owner, x, y)
            && policy::allows_move(x.into(), y.into(), ty.deploys_into.is_some(), |x, y| {
                self.playfield(x, y)
            })
            && if self.sim.control_projection().can_order(self.owner) {
                matches!(
                    self.sim.cell_move_action(
                        self.owner,
                        id,
                        (x, y),
                        CellActionQuery {
                            mouse_over: false,
                            shift: false
                        },
                        self.rules,
                    ),
                    Ok(MoveAction::Move)
                )
            } else {
                self.nonlocal_move(id, e, ty, (x, y))
            }
    }

    // The stock click query requires the offline PlayerPtr. Do not mutate
    // the live session to answer another seat's cursor query.
    fn nonlocal_move(&self, id: u64, e: &GameEntity, ty: &ObjectType, cell @ (x, y): Cell) -> bool {
        let Some(ground) = self.sim.resolved_terrain().and_then(|g| g.cell(x, y)) else {
            return false;
        };
        !e.is_deployed()
            && !e.infantry_deploy_doing()
            && !ground.is_low_bridge_tube_cell()
            && !matches!(
                self.sim
                    .foot_cell_shroud_action(self.owner, id, cell, self.rules),
                Some(MoveAction::NoMove)
            )
            && (ty.speed_type == SpeedType::Winged
                || ground.bridge_deck_level_if_any().is_some() && !ty.naval
                || is_passable_for_zone(ground.zone_type, ty.movement_zone)
                    && ground
                        .speed_costs
                        .cost_for_speed_type(ty.speed_type)
                        .is_some_and(|cost| f32::from_bits(cost.bits()) > 0.01))
    }

    pub fn can_attack_move(&self, id: u64) -> bool {
        self.sim.techno_can_attack_move(id, self.rules)
    }

    fn can_attack(&self, id: u64, e: &GameEntity, ty: &ObjectType, target: u64) -> bool {
        let role = policy::classify_role(
            ty.engineer,
            ty.agent,
            ty.infiltrate,
            combat_weapon::is_armed(e, ty, self.sim.entities(), self.rules, self.sim.interner()),
        );
        if role != Role::Combat
            || !matches!(
                visible_contact(self.sim, self.rules, self.owner, target),
                Some((_, Relation::Enemy))
            )
        {
            return false;
        }
        let facts = TargetFacts {
            relation: Relation::Enemy,
            visible: true,
            building: false,
            infantry: false,
            capturable: false,
            spyable: false,
            damaged: false,
            selling: false,
        };
        policy::allows_target(TargetAction::Attack, role, facts, false)
            && !matches!(
                self.sim.selected_weapon_fire_error(
                    self.rules,
                    id,
                    TargetKind::Entity(target),
                    true
                ),
                FireError::Illegal | FireError::Cant
            )
    }

    fn foundation_visible(&self, ty: &ObjectType, (x, y): Cell) -> bool {
        ty.foundation.cell_offsets().all(|(dx, dy)| {
            x.checked_add_signed(dx)
                .zip(y.checked_add_signed(dy))
                .is_some_and(|cell| self.visible_cell(cell))
        })
    }

    fn can_place(&self, ty: &ObjectType, (x, y): Cell, lifted: Option<&LiftedUnit>) -> bool {
        if !self.foundation_visible(ty, (x, y)) {
            return false;
        }
        let cells = self.sim.resolved_terrain().map(NativeCellQuery::isolated);
        can_place_building_at(
            self.sim,
            self.rules,
            Some(self.rules.overlay_registry()),
            ty,
            (x as i16, y as i16),
            lifted.is_none().then_some(self.owner),
            cells.as_ref(),
            lifted,
        )
    }

    fn deploy(&self, id: u64, e: &GameEntity, ty: &ObjectType) -> Option<Command> {
        if [e.mission.current().known(), e.mission.queued().known()]
            .contains(&Some(MissionType::Unload))
        {
            return None;
        }
        let (x, y) = (e.position.rx(), e.position.ry());
        match e.category() {
            EntityCategory::Unit => {
                let yard = self.rules.object(ty.deploys_into.as_deref()?)?;
                let origin = (x.checked_sub(1)?, y.checked_sub(1)?);
                let inside =
                    policy::allows_move(x.into(), y.into(), true, |x, y| self.playfield(x, y));
                (inside && self.can_place(yard, origin, Some(&LiftedUnit::read(self.sim, id))))
                    .then_some(Command::DeployMcv { entity_id: id })
            }
            EntityCategory::Infantry
                if ty.deploy_fire && self.sim.can_deploy_slash_unload(id, self.rules) =>
            {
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
                if is_building && factory.is_some_and(|f| f.object.is_some()) {
                    return None;
                }
                let buildable = production::can_build(
                    self.sim,
                    self.rules,
                    self.owner,
                    ty,
                    false,
                    !is_building,
                ) == CanBuild::Yes
                    && production::build_options_for_types(self.sim, self.rules, name, [type_id])
                        .iter()
                        .any(|b| b.enabled && b.queue_category == *lane);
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
            Kind::Place if is_building(*lane) => {
                let (rx, ry) = order.cell()?;
                let ready = factory?.complete_object()?.type_id == type_id;
                (ready
                    && (rx, ry) != (0, 0)
                    && self.can_place(ty, (rx, ry), None)
                    && production::is_within_build_area(self.sim, self.rules, name, ty, rx, ry))
                .then_some(Command::PlaceReadyBuilding { type_id, rx, ry })
            }
            _ => None,
        }
    }

    pub fn validate(&self, order: &Order) -> Option<Command> {
        if matches!(order.kind, Kind::Produce | Kind::Cancel | Kind::Place) {
            return self.product_command(order);
        }
        if order.product.is_some() {
            return None;
        }
        let id = order.subject;
        let (e, ty) = self.actor(id)?;
        match order.kind {
            Kind::Move | Kind::AttackMove => {
                let (target_rx, target_ry) = order.cell()?;
                if !self.can_move(id, e, ty, (target_rx, target_ry)) {
                    return None;
                }
                if order.kind == Kind::Move {
                    Some(Command::Move {
                        entity_id: id,
                        target_rx,
                        target_ry,
                    })
                } else {
                    self.can_attack_move(id).then_some(Command::AttackMove {
                        entity_id: id,
                        target: None,
                        destination: Some(TargetKind::Cell(target_rx, target_ry)),
                    })
                }
            }
            Kind::Attack if order.arg2 == 0 && self.can_attack(id, e, ty, order.arg1) => {
                Some(Command::Attack {
                    attacker_id: id,
                    target_id: order.arg1,
                })
            }
            Kind::Deploy if order.arg1 == 0 && order.arg2 == 0 => self.deploy(id, e, ty),
            _ => None,
        }
    }

    pub fn move_cells(&self, id: u64) -> impl Iterator<Item = Cell> + '_ {
        let actor = self.actor(id);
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
            .filter_map(move |(dx, dy)| {
                let (e, ty) = actor?;
                let x = e.position.rx().checked_add_signed(dx)?;
                let y = e.position.ry().checked_add_signed(dy)?;
                self.can_move(id, e, ty, (x, y)).then_some((x, y))
            })
    }
}
