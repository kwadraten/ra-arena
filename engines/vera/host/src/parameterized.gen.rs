// Generated from protocol/actions.toml by tools/protocol-codegen/generate.py. Do not edit.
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
        Self::MoveTarget,
        Self::AttackMoveTarget,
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
        Self::SetRally,
        Self::PrimaryFactory,
        Self::PowerToggle,
        Self::SetArchive,
    ];
}
