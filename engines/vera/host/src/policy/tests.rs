use super::*;
use Relation::*;
use Role::*;
use TargetAction::*;

const RELATIONS: [Relation; 5] = [Own, Ally, Enemy, Neutral, Unknown];
const ROLES: [Role; 4] = [Combat, Engineer, Spy, Other];
const ACTIONS: [TargetAction; 6] = [Attack, ForceAttack, Capture, Repair, Infiltrate, Disguise];
const BOOLS: [bool; 2] = [false, true];

fn bit(pack: u8, bit: u8) -> bool {
    pack & (1 << bit) != 0
}

fn facts(relation: Relation, pack: u8) -> TargetFacts {
    TargetFacts {
        relation,
        visible: bit(pack, 0),
        building: bit(pack, 1),
        infantry: bit(pack, 2),
        capturable: bit(pack, 3),
        spyable: bit(pack, 4),
        damaged: bit(pack, 5),
        selling: bit(pack, 6),
    }
}

fn expected(action: TargetAction, role: Role, t: TargetFacts, temporal: bool) -> bool {
    t.visible
        && match action {
            Attack => role == Combat && t.relation == Enemy,
            ForceAttack => {
                role == Combat
                    && (matches!(t.relation, Enemy | Neutral)
                        || t.relation == Own && !temporal && !(t.building && t.selling))
            }
            Capture => {
                role == Engineer
                    && t.building
                    && t.capturable
                    && matches!(t.relation, Enemy | Neutral)
            }
            Repair => {
                role == Engineer && t.relation == Own && t.building && t.damaged && !t.selling
            }
            Infiltrate => role == Spy && t.relation == Enemy && t.building && t.spyable,
            Disguise => role == Spy && t.relation == Enemy && t.infantry,
        }
}

#[test]
fn full_target_matrix() {
    let mut cases = 0;
    for action in ACTIONS {
        for role in ROLES {
            for relation in RELATIONS {
                for bits in 0..128 {
                    for temporal in BOOLS {
                        let t = facts(relation, bits);
                        assert_eq!(
                            allows_target(action, role, t, temporal),
                            expected(action, role, t, temporal),
                            "{action:?} {role:?} {t:?} temporal={temporal}"
                        );
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(
        cases,
        ACTIONS.len() * ROLES.len() * RELATIONS.len() * 128 * BOOLS.len()
    );
    assert_eq!(cases, 30_720);
}

#[test]
fn target_smoke_and_rechecks_after_ownership_changes() {
    for (action, role, relation, pack) in [
        (Attack, Combat, Enemy, 0x05),
        (ForceAttack, Combat, Enemy, 0x05),
        (Capture, Engineer, Enemy, 0x0b),
        (Repair, Engineer, Own, 0x23),
        (Infiltrate, Spy, Enemy, 0x13),
        (Disguise, Spy, Enemy, 0x05),
    ] {
        assert!(allows_target(action, role, facts(relation, pack), false));
        assert!(!allows_target(
            action,
            role,
            facts(relation, pack & !1),
            false
        ));
    }
    let mut tank = facts(Enemy, 0x05);
    assert!(allows_target(Attack, Combat, tank, false));
    tank.relation = Own;
    assert!(!allows_target(Attack, Combat, tank, false));
    assert!(allows_target(ForceAttack, Combat, tank, false));
    let mut lab = facts(Enemy, 0x13);
    assert!(allows_target(Infiltrate, Spy, lab, false));
    lab.relation = Ally;
    assert!(!allows_target(Infiltrate, Spy, lab, false));
    assert!(!allows_temporal_effect(lab.relation));
    let mut yard = facts(Enemy, 0x2b);
    assert!(allows_target(Capture, Engineer, yard, false));
    assert!(!allows_target(Repair, Engineer, yard, false));
    yard.relation = Own;
    assert!(!allows_target(Capture, Engineer, yard, false));
    assert!(allows_target(Repair, Engineer, yard, false));
    let mut depot = facts(Own, 0x63);
    assert!(!allows_target(ForceAttack, Combat, depot, false));
    assert!(!allows_sale(true, false, true));
    depot.relation = Enemy;
    assert!(allows_target(ForceAttack, Combat, depot, false));
    assert!(!allows_sale(false, false, false));
}

#[test]
fn roles_and_disguise() {
    let table = [
        Other, Engineer, Other, Engineer, Other, Engineer, Spy, Engineer, Combat, Engineer, Combat,
        Engineer, Other, Engineer, Spy, Engineer,
    ];
    let mut counts = [0; 4];
    for (p, expected) in table.into_iter().enumerate() {
        let p = p as u8;
        let role = classify_role(bit(p, 0), bit(p, 1), bit(p, 2), bit(p, 3));
        assert_eq!(role, expected, "pack={p}");
        counts[role as usize] += 1;
    }
    assert_eq!(counts, [2, 8, 2, 4]);
    let mut grants = 0;
    for ty in BOOLS {
        for house in BOOLS {
            let actual = needs_disguise(ty, house);
            assert_eq!(actual, !(ty && house));
            grants += usize::from(actual);
        }
    }
    assert_eq!(grants, 3);
    assert!(!needs_disguise(true, true));
}

#[test]
fn effects_and_sale() {
    let mut infiltration = 0;
    for relation in RELATIONS {
        assert_eq!(
            allows_temporal_effect(relation),
            matches!(relation, Enemy | Neutral)
        );
        for p in 0..4 {
            let actual = allows_infiltration_effect(relation, bit(p, 0), bit(p, 1));
            assert_eq!(actual, relation == Enemy && p == 3);
            infiltration += usize::from(actual);
        }
    }
    assert_eq!(infiltration, 1);
    for role in ROLES {
        for p in 0..4 {
            assert_eq!(
                allows_force_ground(role, bit(p, 0), bit(p, 1)),
                role == Combat && p == 1
            );
        }
    }
    let mut sales = 0;
    for p in 0..8 {
        let actual = allows_sale(bit(p, 0), bit(p, 1), bit(p, 2));
        assert_eq!(actual, p == 1);
        sales += usize::from(actual);
    }
    assert_eq!(sales, 1);
}

#[test]
fn transport_matrices_and_capacity() {
    let mut board = (0, 0);
    let mut repair = (0, 0);
    for r in RELATIONS {
        for p in 0..8 {
            let actual = allows_board(r, bit(p, 0), bit(p, 1), bit(p, 2));
            assert_eq!(actual, r == Own && p == 7);
            board.0 += 1;
            board.1 += usize::from(actual);
        }
        for p in 0..32 {
            let actual =
                allows_vehicle_repair(r, bit(p, 0), bit(p, 1), bit(p, 2), bit(p, 3), bit(p, 4));
            assert_eq!(actual, r == Own && p == 31);
            repair.0 += 1;
            repair.1 += usize::from(actual);
        }
    }
    let mut unload = (0, 0);
    for p in 0..16 {
        let actual = allows_unload(bit(p, 0), bit(p, 1), bit(p, 2), bit(p, 3));
        assert_eq!(actual, p == 15);
        unload.0 += 1;
        unload.1 += usize::from(actual);
    }
    assert_eq!(board, (40, 1));
    assert_eq!(unload, (16, 1));
    assert_eq!(repair, (160, 1));
    for capacity in [4, 5, 5, 12, 0, 0, 0] {
        assert_eq!(allows_board(Own, true, capacity > 0, true), capacity > 0);
    }
    for capacity in [3, 2, 6, 8] {
        assert!(allows_board(Own, true, capacity > 0, true));
    }
}

#[test]
fn moves_and_wire_bounds() {
    const EDGES: [(i32, i32); 6] = [(0, 16), (511, 16), (16, 0), (16, 511), (0, 0), (511, 511)];
    for (x, y) in EDGES.into_iter().chain([(0, 511), (511, 0), (255, 255)]) {
        assert!(in_wire_bounds(x, y));
        assert!(allows_move(x, y, false, |_, _| true));
    }
    for (x, y) in EDGES {
        assert!(!allows_move(x, y, true, |x, y| {
            assert!(in_wire_bounds(x, y));
            true
        }));
    }
    for (x, y) in [
        (-1, 0),
        (0, -1),
        (512, 0),
        (0, 512),
        (-1, -1),
        (512, 512),
        (i32::MIN, 0),
        (0, i32::MIN),
        (i32::MAX, 0),
        (0, i32::MAX),
        (i32::MIN, i32::MAX),
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
    ] {
        assert!(!in_wire_bounds(x, y));
        for deployer in BOOLS {
            assert!(!allows_move(x, y, deployer, |_, _| panic!(
                "off-grid callback"
            )));
        }
    }
    let mut cells = std::collections::HashSet::new();
    assert!(allows_move(16, 16, false, |x, y| {
        assert!(cells.insert((x, y)));
        (x, y) == (16, 16)
    }));
    assert_eq!(cells.len(), 1);
    cells.clear();
    assert!(allows_move(16, 16, true, |x, y| in_wire_bounds(x, y)
        && cells.insert((x, y))));
    assert_eq!(cells.len(), 9);
    assert!(!allows_move(16, 16, false, |_, _| false));
    for blocked in cells {
        assert!(!allows_move(16, 16, true, |x, y| {
            assert!(in_wire_bounds(x, y));
            (x, y) != blocked
        }));
    }
}

const _: () = assert!(matches!(
    parse_unsigned("1099511627775", DEFAULT_UNSIGNED_MAX),
    Some(DEFAULT_UNSIGNED_MAX)
));

#[test]
fn unsigned_parser_boundaries_and_strict_ascii() {
    for (s, max, want) in [
        ("0", DEFAULT_UNSIGNED_MAX, 0),
        ("7", DEFAULT_UNSIGNED_MAX, 7),
        ("511", DEFAULT_UNSIGNED_MAX, 511),
        ("000123", DEFAULT_UNSIGNED_MAX, 123),
        (
            "0000000000000000000000000000000000000000",
            DEFAULT_UNSIGNED_MAX,
            0,
        ),
        ("1099511627775", DEFAULT_UNSIGNED_MAX, DEFAULT_UNSIGNED_MAX),
        ("4294967295", DEFAULT_UNSIGNED_MAX, u32::MAX.into()),
        ("99", 100, 99),
        ("100", 100, 100),
        ("5", 5, 5),
        ("0", 0, 0),
        ("00", 0, 0),
        ("18446744073709551615", u64::MAX, u64::MAX),
    ] {
        assert_eq!(parse_unsigned(s, max), Some(want));
    }
    for s in [
        "", "+5", "-0", " 1", "1 ", "1\t", "1\n", "x1", "1x", "1x2", "0x1f", "1.5", "1e3", "12,3",
        "\x012", "¥5", "--", "++", "  ", "１２",
    ] {
        assert_eq!(parse_unsigned(s, DEFAULT_UNSIGNED_MAX), None);
    }
    for (s, max) in [
        ("1099511627776", DEFAULT_UNSIGNED_MAX),
        ("999999999999999999999999999999", DEFAULT_UNSIGNED_MAX),
        ("101", 100),
        ("1000", 100),
        ("4", 3),
        ("34", 3),
        ("18446744073709551616", u64::MAX),
        ("18446744073709551617", u64::MAX),
        ("184467440737095516150", u64::MAX),
        ("1099511627776x", DEFAULT_UNSIGNED_MAX),
        ("10995116277x", DEFAULT_UNSIGNED_MAX),
    ] {
        assert_eq!(parse_unsigned(s, max), None);
    }
}
