#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Own,
    Ally,
    Enemy,
    Neutral,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Combat,
    Engineer,
    Spy,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetAction {
    Attack,
    ForceAttack,
    Capture,
    Repair,
    Infiltrate,
    Disguise,
}

#[derive(Clone, Copy, Debug)]
pub struct TargetFacts {
    pub relation: Relation,
    pub visible: bool,
    pub building: bool,
    pub infantry: bool,
    pub capturable: bool,
    pub spyable: bool,
    pub damaged: bool,
    pub selling: bool,
}

pub const fn classify_role(engineer: bool, agent: bool, infiltrate: bool, armed: bool) -> Role {
    match (engineer, agent, infiltrate, armed) {
        (true, _, _, _) => Role::Engineer,
        (_, true, true, _) => Role::Spy,
        (_, _, false, true) => Role::Combat,
        _ => Role::Other,
    }
}

pub const fn needs_disguise(type_matches: bool, house_matches: bool) -> bool {
    !type_matches || !house_matches
}

pub const fn allows_infiltration_effect(relation: Relation, spy: bool, spyable: bool) -> bool {
    matches!(relation, Relation::Enemy) && spy && spyable
}

pub const fn allows_temporal_effect(relation: Relation) -> bool {
    matches!(relation, Relation::Enemy | Relation::Neutral)
}

pub const fn allows_force_ground(role: Role, visible: bool, temporal: bool) -> bool {
    matches!(role, Role::Combat) && visible && !temporal
}

pub const fn allows_board(relation: Relation, visible: bool, transport: bool, enter: bool) -> bool {
    matches!(relation, Relation::Own) && visible && transport && enter
}

pub const fn allows_unload(own: bool, ready: bool, occupied: bool, unload: bool) -> bool {
    own && ready && occupied && unload
}

pub const fn allows_vehicle_repair(
    relation: Relation,
    visible: bool,
    vehicle: bool,
    damaged: bool,
    weapon: bool,
    repair: bool,
) -> bool {
    matches!(relation, Relation::Own) && visible && vehicle && damaged && weapon && repair
}

pub const fn allows_target(
    action: TargetAction,
    role: Role,
    t: TargetFacts,
    temporal: bool,
) -> bool {
    use Relation::*;
    use Role::{Combat, Engineer, Spy};
    use TargetAction::*;
    if !t.visible {
        return false;
    }
    match (action, role, t.relation) {
        (Attack, Combat, Enemy) | (ForceAttack, Combat, Enemy | Neutral) => true,
        (ForceAttack, Combat, Own) => !(temporal || t.building && t.selling),
        (Capture, Engineer, Enemy | Neutral) => t.building && t.capturable,
        (Repair, Engineer, Own) => t.building && t.damaged && !t.selling,
        (Infiltrate, role, relation) => {
            t.building && allows_infiltration_effect(relation, matches!(role, Spy), t.spyable)
        }
        (Disguise, Spy, Enemy) => t.infantry,
        _ => false,
    }
}

pub const fn allows_sale(owned: bool, unsellable: bool, selling: bool) -> bool {
    owned && !unsellable && !selling
}

pub const fn in_wire_bounds(x: i32, y: i32) -> bool {
    x >= 0 && x <= 511 && y >= 0 && y <= 511
}

pub fn allows_move(
    x: i32,
    y: i32,
    deployer: bool,
    mut usable: impl FnMut(i32, i32) -> bool,
) -> bool {
    in_wire_bounds(x, y)
        && usable(x, y)
        && (!deployer
            || (-1..=1).all(|dx| {
                (-1..=1).all(|dy| {
                    (dx, dy) == (0, 0) || (in_wire_bounds(x + dx, y + dy) && usable(x + dx, y + dy))
                })
            }))
}

pub const DEFAULT_UNSIGNED_MAX: u64 = 0xffffffffff;

pub const fn parse_unsigned(text: &str, max: u64) -> Option<u64> {
    let mut bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0;
    while let Some((&byte, rest)) = bytes.split_first() {
        if !byte.is_ascii_digit() {
            return None;
        }
        let digit = (byte - b'0') as u64;
        if digit > max || value > (max - digit) / 10 {
            return None;
        }
        value = value * 10 + digit;
        bytes = rest;
    }
    Some(value)
}

#[cfg(test)]
mod tests;
