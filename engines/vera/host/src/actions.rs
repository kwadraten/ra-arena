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
        production::{self, CanBuild, FactoryPauseReason, FactoryView, ProductionCategory},
        world::{ArenaAction, Simulation},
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
pub enum Scope {
    Cell,
    ForceCell,
    Target,
    TransportTarget,
    Unit,
    Building,
    Product,
    Placement,
}

macro_rules! action_kinds {
    ($($kind:ident: $name:literal => $scope:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

action_kinds! {
    Move: "move" => Cell,
    AttackMove: "attack_move" => Cell,
    Harvest: "harvest" => Cell,
    ForceCell: "force_attack" => ForceCell,
    Attack: "attack" => Target,
    ForceTarget: "force_attack_target" => Target,
    Capture: "capture" => Target,
    Infiltrate: "infiltrate" => Target,
    EngineerRepair: "engineer_repair" => Target,
    Disguise: "disguise" => Target,
    Board: "board" => TransportTarget,
    RepairVehicle: "repair_vehicle" => TransportTarget,
    Deploy: "deploy" => Unit,
    Unload: "unload" => Unit,
    Repair: "repair" => Building,
    Sell: "sell" => Building,
    Produce: "produce" => Product,
    Hold: "hold" => Product,
    Resume: "resume" => Product,
    Cancel: "cancel" => Product,
    Place: "place" => Placement,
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

fn near(e: &GameEntity, (x, y): Cell) -> bool {
    e.position.rx().abs_diff(x).max(e.position.ry().abs_diff(y)) <= 5
}

impl<'a> Checks<'a> {
    pub fn actor(&self, id: u64) -> Option<(&'a GameEntity, &'a ObjectType)> {
        let e = self.sim.entities().get(id)?;
        let ty = self.sim.entity_object_type(e, self.rules)?;
        (e.owner() == self.owner
            && in_world(e)
            && e.category() != EntityCategory::Structure
            && !ty.invisible_in_game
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
            && self.sim.effective_shared_cell_dummy().detached(|| {
                cell_is_in_playfield_height_aware(
                    (x, y),
                    self.sim.playfield_bounds(),
                    self.sim.resolved_terrain(),
                )
            })
    }

    pub fn visible_cell(&self, (x, y): Cell) -> bool {
        self.sim.fog().is_cell_visible(self.owner, x, y) && self.playfield(x.into(), y.into())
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
                        && self
                            .sim
                            .entity_object_type(rider, self.rules)
                            .is_some_and(|t| t.engineer)
                })
    }

    fn selling(e: &GameEntity) -> bool {
        [e.mission.current().known(), e.mission.queued().known()]
            .contains(&Some(MissionType::Selling))
    }

    fn building_command(&self, order: &Order) -> Option<Command> {
        let id = order.subject;
        let building = self.sim.entities().get(id)?;
        let ty = self.sim.entity_object_type(building, self.rules)?;
        if order.arg1 != 0
            || order.arg2 != 0
            || building.category() != EntityCategory::Structure
            || building.owner() != self.owner
            || !in_world(building)
            || ty.invisible_in_game
            || Self::selling(building)
        {
            return None;
        }
        match order.kind {
            Kind::Repair
                if !building.building.repairing.is_on()
                    && building.health.current() < ty.strength
                    && production::can_repair_building(self.sim, self.rules, id) =>
            {
                Some(Command::ToggleRepair { entity_id: id })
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
        let kind = self.sim.entity_object_type(object, self.rules)?;
        let cell = (object.position.rx(), object.position.ry());
        if (order.kind == Kind::ForceTarget && !near(e, cell)) || !self.visible_cell(cell) {
            return None;
        }
        let building = object.category() == EntityCategory::Structure;
        let relation = if object.owner() == self.owner {
            if !in_world(object) || kind.invisible_in_game {
                return None;
            }
            Relation::Own
        } else {
            visible_contact(self.sim, self.rules, self.owner, target)?.1
        };
        let damaged = object.health.current() < kind.strength;
        let object_target = TargetKind::Entity(target);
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
            selling: building && Self::selling(object),
        };
        let force = order.kind == Kind::ForceTarget;
        if order.kind == Kind::Capture && (facts.selling || object.is_warped_out()) {
            return None;
        }
        if self.role(e, ty) != role
            || !policy::allows_target(policy_action, role, facts, false)
            || (force
                && (relation == Relation::Own && !building && self.actor(target).is_none()
                    || relation == Relation::Enemy
                        && matches!(
                            self.action(actor, object_target, false),
                            ArenaAction::Attack { .. }
                        )))
            || (order.kind == Kind::Disguise
                && e.seldom.disguise.as_ref().is_some_and(|d| {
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

    fn can_place(&self, ty: &ObjectType, (x, y): Cell, lifted: Option<&LiftedUnit>) -> bool {
        if !self.foundation_visible(ty, (x, y)) {
            return false;
        }
        let cells = self.sim.resolved_terrain().map(NativeCellQuery::isolated);
        self.sim.effective_shared_cell_dummy().detached(|| {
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
        })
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
                    && production::is_within_build_area(self.sim, self.rules, name, ty, rx, ry))
                .then_some(Command::PlaceReadyBuilding { type_id, rx, ry })
            }
            _ => None,
        }
    }

    pub fn validate(&self, order: &Order) -> Option<Command> {
        let scope = order.kind.scope();
        if matches!(scope, Scope::Product | Scope::Placement) {
            return self.product_command(order);
        }
        if order.product.is_some() {
            return None;
        }
        if scope == Scope::Building {
            return self.building_command(order);
        }
        let id = order.subject;
        let (e, ty) = self.actor(id)?;
        if matches!(scope, Scope::Target | Scope::TransportTarget) {
            return self.target_command(order, e, ty);
        }
        match order.kind {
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
                    ![e.mission.current().known(), e.mission.queued().known()]
                        .contains(&Some(MissionType::Unload))
                        && self.playfield(e.position.rx().into(), e.position.ry().into()),
                    e.passenger_role().cargo().is_some_and(|c| c.count() != 0),
                    self.sim.can_deploy_slash_unload(id, self.rules),
                )
                .then_some(Command::UnloadPassengers { transport_id: id })
            }
            _ => None,
        }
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
        if !near(e, cell) || cell == (e.position.rx(), e.position.ry()) || !self.visible_cell(cell)
        {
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
            ArenaAction::Harvest => kinds[0] = Some(Kind::Harvest),
            _ => {}
        }
        if force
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
