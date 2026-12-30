//! Local topological alternatives around a mineral or forward base. A
//! through route must still reach the outside after the preceding route's
//! narrow band is closed. This is a lower bound for this greedy selection.
use super::*;
const R: i32 = 12;
const W: usize = (R * 2 + 1) as usize;
const COUNT: usize = W * W;
#[derive(Clone, Copy, Default, Debug)]
pub struct Access {
    pub edge: u8,
    pub avenues: Option<u8>,
    pub rays: u8,
}

pub fn bearing(a: Cell, b: Cell) -> u8 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    if dx.abs() > 2 * dy.abs() {
        if dx >= 0 { 0 } else { 4 }
    } else if dy.abs() > 2 * dx.abs() {
        if dy >= 0 { 2 } else { 6 }
    } else {
        match (dx >= 0, dy >= 0) {
            (true, true) => 1,
            (false, true) => 3,
            (false, false) => 5,
            (true, false) => 7,
        }
    }
}

impl Access {
    pub fn directs(self, d: u8) -> bool {
        self.rays
            & (1u8.rotate_left(d.into())
                | 1u8.rotate_left((d + 1).into())
                | 1u8.rotate_left((d + 7).into()))
            != 0
    }
    pub fn towards(self, d: u8) -> u8 {
        for delta in 0..=4 {
            for k in [(d + delta) % 8, (d + 8 - delta) % 8] {
                if self.rays & (1 << k) != 0 {
                    return k;
                }
            }
        }
        d % 8
    }
}
fn index_of(dx: i32, dy: i32) -> Option<usize> {
    (dx.abs() <= R && dy.abs() <= R).then(|| (dx + R) as usize + W * (dy + R) as usize)
}
fn local(i: usize) -> (i32, i32) {
    ((i % W) as i32 - R, (i / W) as i32 - R)
}
const NONE: usize = usize::MAX;
fn explore(
    nodes: &[Option<(u8, i8)>; COUNT],
    origin: usize,
    reach: &mut u8,
) -> Option<(usize, [usize; COUNT])> {
    let mut via = [NONE; COUNT];
    via[origin] = origin;
    let mut open = VecDeque::from([origin]);
    let mut end = None;
    while let Some(i) = open.pop_front() {
        let (x, y) = local(i);
        if x.abs().max(y.abs()) == R {
            let d = bearing(Cell(0, 0), Cell(x, y));
            *reach |= 1 << d;
            end.get_or_insert(i);
            continue;
        }
        let (flags, z) = nodes[i]?;
        let mut orthogonal = [false; 4];
        for (k, (dx, dy)) in DIRS.into_iter().enumerate() {
            let Some(j) = index_of(x + dx, y + dy) else {
                continue;
            };
            let Some((f, h)) = nodes[j] else {
                continue;
            };
            if (f | flags) & 8 == 0 && z.abs_diff(h) > 1 {
                continue;
            }
            if k < 4 {
                orthogonal[k] = true;
            } else if !orthogonal[usize::from(dx < 0) * 2]
                || !orthogonal[1 + usize::from(dy < 0) * 2]
            {
                continue;
            }
            if via[j] == NONE {
                via[j] = i;
                open.push_back(j);
            }
        }
    }
    end.map(|j| (j, via))
}
pub fn survey(map: &Geography, center: Cell) -> Access {
    // Map coordinates are isometric. The four map normals are diagonal.
    let edge = [(9, 9), (9, -9), (-9, 9), (-9, -9)]
        .into_iter()
        .filter(|&d| !map.atlas.inside(shift(center, d)))
        .count()
        .min(2) as u8;
    let mut access = Access {
        edge,
        avenues: None,
        rays: 255,
    };
    if !map.has_terrain() {
        return access;
    }
    let mut nodes = [None; COUNT];
    let mut origin = None;
    for (i, n) in nodes.iter_mut().enumerate() {
        let (x, y) = local(i);
        let p = shift(center, (x, y));
        if !map.atlas.inside(p) {
            continue;
        }
        let Some((f, z, land)) = map.surface(p) else {
            continue;
        };
        if !matches!(pass(Mode::Track, f, land, true), Pass::Open(_)) {
            continue;
        }
        *n = Some((f, z));
        let d = x * x + y * y;
        if d <= 9 && origin.is_none_or(|(best, _)| d < best) {
            origin = Some((d, i));
        }
    }
    let Some((_, root)) = origin else {
        return access;
    };
    access.rays = 0;
    let mut routes = 0;
    for _ in 0..3 {
        let Some((mut i, via)) = explore(&nodes, root, &mut access.rays) else {
            break;
        };
        routes += 1;
        while i != root {
            let (x, y) = local(i);
            if x.abs().max(y.abs()) >= 4 {
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if let Some(j) = index_of(x + dx, y + dy)
                            && j != root
                        {
                            nodes[j] = None;
                        }
                    }
                }
            }
            i = via[i];
        }
    }
    access.avenues = Some(routes);
    access
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn ground(rows: Vec<[i32; 5]>) -> Geography {
        let mut map = Geography::default();
        map.atlas.map_hash = "a".repeat(64);
        map.atlas.rules_hash = "b".repeat(64);
        map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
        map
    }
    #[test]
    fn open_ground_one_entrance_and_two_opposed_gates() {
        let p = Cell(25, 25);
        let open = survey(&ground((5..45).map(|i| [i, 5, 44, 65, 0]).collect()), p);
        assert_eq!((open.avenues, open.rays), (Some(3), 255));
        let mouth = survey(&ground(vec![[25, 25, 24, 65, 0]]), p);
        assert_eq!((mouth.avenues, mouth.rays), (Some(1), 1));
        assert!(mouth.directs(0) && !mouth.directs(4));
        assert_eq!(mouth.towards(5), 0);
        let through = survey(&ground(vec![[25, 6, 40, 65, 0]]), p);
        assert_eq!((through.avenues, through.rays), (Some(2), 17));
    }
    #[test]
    fn missing_input_is_distinct_from_a_closed_basin() {
        let p = Cell(25, 25);
        assert_eq!(survey(&Geography::default(), p).avenues, None);
        let blocked = ground(vec![[25, 23, 6, 65, 0], [25, 29, 14, 65, 5]]);
        assert_eq!(survey(&blocked, p).avenues, Some(0));
        let bridge = ground(vec![[25, 23, 6, 65, 0], [25, 29, 14, 73, 5]]);
        assert_eq!(survey(&bridge, p).avenues, Some(1));
    }
}
