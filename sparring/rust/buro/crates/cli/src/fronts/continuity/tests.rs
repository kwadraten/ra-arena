use super::*;

fn journey(origin: Cell, points: &[Cell]) -> Journey {
    Journey {
        mission: Assignment::new(Role::Patrol, Cell(50, 50), 0, 0),
        assigned: Cell(50, 50),
        attack: false,
        points: points.to_vec(),
        cursor: 0,
        sent: 0,
        progress: 0,
        closest: origin.d(points[0]),
    }
}
#[test]
fn being_next_to_a_turn_is_not_rounding_it() {
    let p = Cell(7, 14);
    let mut j = journey(p, &[Cell(8, 14), Cell(8, 13), Cell(10, 11)]);
    for now in [16, 32, 48] {
        assert_eq!(j.update(p, p, now), None);
        assert_eq!(
            j.cursor, 0,
            "a one-cell approach cannot cut a diagonal through a corner"
        );
        assert_eq!(j.progress, 0);
    }
    assert_eq!(j.update(Cell(8, 14), p, 64), None);
    assert_eq!(j.cursor, 1);
    assert_eq!(j.update(Cell(8, 13), Cell(8, 14), 80), None);
    assert_eq!(j.cursor, 2);
}
#[test]
fn only_an_observed_pass_or_arrival_advances_a_native_leg() {
    let mut j = journey(Cell(1, 3), &[Cell(5, 3), Cell(5, 10)]);
    assert_eq!(j.update(Cell(3, 3), Cell(1, 3), 16), None);
    assert_eq!(j.cursor, 0);
    assert_eq!(j.update(Cell(4, 3), Cell(3, 3), 32), None);
    assert_eq!(j.cursor, 0);
    assert_eq!(j.update(Cell(5, 5), Cell(4, 3), 48), None);
    assert_eq!(j.cursor, 1);
    assert_eq!(j.progress, 48);
    assert_eq!(j.update(Cell(5, 10), Cell(5, 8), 96), Some("reached"));
}
#[test]
fn progress_deadline_is_not_refreshed_by_a_decision_or_by_sideways_motion() {
    let p = Cell(3, 8);
    let mut j = journey(p, &[Cell(11, 8)]);
    for now in [16, 32, 48, 64] {
        assert_eq!(j.update(Cell(3, 9), p, now), None);
    }
    assert_eq!(j.update(p, Cell(3, 9), 80), Some("stalled"));
    let mut j = journey(p, &[Cell(21, 8)]);
    assert_eq!(j.update(Cell(4, 8), p, 64), None);
    assert_eq!(j.update(Cell(5, 8), Cell(4, 8), 128), None);
    assert_eq!(j.update(Cell(6, 8), Cell(5, 8), 192), None);
    assert_eq!(j.update(Cell(7, 8), Cell(6, 8), 240), Some("expired"));
}
