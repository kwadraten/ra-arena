// Generated from protocol/actions.toml and protocol/transport/vr1.toml by tools/protocol-codegen/generate.py. Do not edit.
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

action_kinds! {
    Move: "move" => Cell,
    AttackMove: "attack_move" => Cell,
    March: "march" => Cell,
    AttackMarch: "attack_march" => Cell,
    MarchPath: "march_path" => Cell,
    AttackMarchPath: "attack_march_path" => Cell,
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
    Stop: "stop" => Unit,
    Scatter: "scatter" => Unit,
    Guard: "guard" => Unit,
    GuardCell: "guard_cell" => Cell,
    GuardTarget: "guard_target" => Target,
    FireGround: "fire_ground" => Cell,
    TurretFire: "turret_fire" => Cell,
    SetRally: "set_rally" => Cell,
    PrimaryFactory: "primary_factory" => Building,
    Enter: "enter" => Target,
    Garrison: "garrison" => Target,
    PlantC4: "plant_c4" => Target,
    MoveTarget: "move_target" => Target,
    AttackMoveTarget: "attack_move_target" => Target,
    SellWall: "sell_wall" => WorldCell,
    Detonate: "detonate" => WorldTarget,
    Recycle: "recycle" => Target,
    SuperWeapon: "superweapon" => SuperWeapon,
    PowerToggle: "power_toggle" => Building,
    SetArchive: "set_archive" => Target,
    Deploy: "deploy" => Unit,
    Unload: "unload" => Unit,
    Repair: "repair" => Building,
    StopRepair: "stop_repair" => Building,
    Surrender: "surrender" => House,
    Undeploy: "undeploy" => Building,
    Sell: "sell" => Building,
    Produce: "produce" => Product,
    Hold: "hold" => Product,
    Resume: "resume" => Product,
    Cancel: "cancel" => Product,
    Place: "place" => Placement,
}

impl Kind {
    pub const PARAMETERIZED: &[Self] = &[
        Self::Stop,
        Self::Scatter,
        Self::Guard,
        Self::GuardCell,
        Self::GuardTarget,
        Self::Move,
        Self::AttackMove,
        Self::March,
        Self::AttackMarch,
        Self::MarchPath,
        Self::AttackMarchPath,
        Self::Board,
        Self::MoveTarget,
        Self::AttackMoveTarget,
        Self::FireGround,
        Self::TurretFire,
        Self::SetRally,
        Self::PrimaryFactory,
        Self::Enter,
        Self::Garrison,
        Self::PlantC4,
        Self::Recycle,
        Self::PowerToggle,
        Self::SetArchive,
    ];
    pub const BUILDING_PARAMETERS: &[Self] = &[
        Self::TurretFire,
        Self::SetRally,
        Self::PrimaryFactory,
        Self::PowerToggle,
        Self::SetArchive,
    ];

    pub fn path(self) -> bool {
        matches!(self, Self::MarchPath | Self::AttackMarchPath)
    }

    pub fn march(self) -> bool {
        matches!(self, Self::March | Self::AttackMarch | Self::MarchPath | Self::AttackMarchPath)
    }
}

impl Order {
    pub fn key(&self) -> OrderKey {
        if let Some((_, lane)) = self.product.as_ref() {
            return OrderKey::Production(lane_name(*lane));
        }
        match self.kind {
            Kind::SellWall => OrderKey::Wall(self.arg1, self.arg2),
            Kind::Detonate => OrderKey::Object(self.arg1),
            Kind::SuperWeapon => OrderKey::SuperWeapon,
            Kind::Surrender => OrderKey::Surrender,
            _ => OrderKey::Object(self.subject),
        }
    }
}
