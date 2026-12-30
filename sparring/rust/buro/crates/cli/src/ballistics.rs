//! Shared structure geometry and shot-timing primitives.
//! Values are planning estimates only, never command permissions.
use crate::world::Cell;
use buro_search::SCALE;

/// Cell containing the center of the foundation. Range tests keep the
/// sub-cell precision of structure_center_distance.
pub(crate) fn middle(at: Cell, (w, h): (i32, i32)) -> Cell {
    Cell(at.0 + w.max(1) / 2, at.1 + h.max(1) / 2)
}

/// The cell of a house that is nearest to `to`.
pub(crate) fn edge(at: Cell, size: (i32, i32), to: Cell) -> Cell {
    Cell(
        to.0.clamp(at.0, at.0 + (size.0 - 1).max(0)),
        to.1.clamp(at.1, at.1 + (size.1 - 1).max(0)),
    )
}

pub fn structure_center_distance(from: Cell, at: Cell, size: (i32, i32)) -> i32 {
    let (w, h) = size;
    let x = (from.0 - at.0) * SCALE + (1 - w) * SCALE / 2;
    let y = (from.1 - at.1) * SCALE + (1 - h) * SCALE / 2;
    ((i64::from(x).pow(2) + i64::from(y).pow(2)) as u64).isqrt() as i32
}

pub fn footprint_radius(size: (i32, i32), arcing: bool) -> i32 {
    if arcing { 0 } else { (size.0 + size.1) * 64 }
}

pub fn structure_distance(
    from: Cell,
    at: Cell,
    size: (i32, i32),
    arcing: bool,
    range: i32,
) -> (i32, i32) {
    let center = structure_center_distance(from, at, size);
    (
        center,
        (center - footprint_radius(size, arcing) - range).max(0),
    )
}

pub fn approach_delay(gap: i32, speed: i32) -> i32 {
    (gap + speed.max(1) - 1) / speed.max(1)
}

pub fn aim_delay(inviso: bool) -> i32 {
    if inviso { 16 } else { 32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_distance_center_radius_and_gap() {
        let size = (4, 4);
        let from = Cell(10, 20);
        let at = Cell(20, 20);
        // Center offset is 10 cells plus the (1 - width) half-cell correction
        // on both axes, so the center distance is isqrt(2944^2 + 384^2).
        assert_eq!(structure_center_distance(from, at, size), 2968);
        let (center, gap) = structure_distance(from, at, size, false, 512);
        assert_eq!(center, 2968);
        assert_eq!(gap, 2968 - 512 - 512);
        let (_, arcing_gap) = structure_distance(from, at, size, true, 512);
        assert_eq!(arcing_gap, 2968 - 512);
    }

    #[test]
    fn approach_and_aim_delays_round_and_select_weapon_slot() {
        assert_eq!(approach_delay(0, 16), 0);
        assert_eq!(approach_delay(1, 16), 1);
        assert_eq!(approach_delay(32, 16), 2);
        assert_eq!(approach_delay(5, 0), 5);
        assert_eq!((aim_delay(true), aim_delay(false)), (16, 32));
    }
}
