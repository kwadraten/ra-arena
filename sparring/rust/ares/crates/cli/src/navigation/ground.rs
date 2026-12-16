use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Track,
    Foot,
    Water,
    Amphibious,
    Air,
}
impl Mode {
    pub(super) fn of(u: Object, s: crate::rules::Stats) -> Self {
        if s.aircraft || s.air || u.category == "aircraft" {
            Self::Air
        } else if s.amphibious {
            Self::Amphibious
        } else if s.naval || u.category == "naval" {
            Self::Water
        } else if u.category == "infantry" {
            Self::Foot
        } else {
            Self::Track
        }
    }
}
#[derive(PartialEq, Eq, Debug)]
pub(super) enum Pass {
    Open(u32),
    Closed,
    Unknown,
}

pub(super) fn pass(m: Mode, flags: u8, land: Option<u8>, static_map: bool) -> Pass {
    use Mode::*;
    use Pass::*;
    if m == Air {
        return Open(10);
    }
    if flags & 8 != 0 {
        return if m == Water || matches!(land, Some(3 | 4)) {
            Unknown
        } else {
            Open(22)
        };
    }
    if let Some(k) = land {
        return match (m, k) {
            (_, 3 | 4) => Closed,
            (Water, 2) | (Amphibious, 2) => Open(10),
            (Water, _) => Closed,
            (Amphibious, 6) => Open(17),
            (_, 2 | 6) => Closed,
            (_, 10) => Unknown,
            (Foot, 5) => Open(12),
            (Foot, 8 | 11) => Open(20),
            (_, 5 | 11) => Open(15),
            (_, 8) => Open(13),
            (Amphibious, 0 | 7) => Open(13),
            (_, 0 | 1 | 7 | 9) => Open(10),
            _ => Unknown,
        };
    }
    if !static_map || flags & 32 != 0 {
        return Unknown;
    }
    if flags & 16 != 0 {
        return Closed;
    }
    match m {
        Water | Amphibious if flags & 4 != 0 => Open(10),
        Foot if flags & 64 != 0 => Open(10),
        Track | Amphibious if flags & 1 != 0 => Open(10),
        _ => Closed,
    }
}

const MAX_CELLS: usize = 32768;
// Four-connected components of the supplied static map, cached once. A separate
// amphibious flood distinguishes water separation from an ordinary cliff.
pub(super) fn topology(map: &Geography, home: Cell) -> NavReport {
    let mut r = NavReport::default();
    if !map.has_terrain() {
        return r;
    }
    let Some((_, base, _)) = map.surface(home) else {
        return r;
    };
    let mut seen = vec![0u8; N];
    for (marker, mode) in [(1, Mode::Track), (2, Mode::Amphibious)] {
        let mut q = VecDeque::from([home]);
        seen[index(home).unwrap()] = marker;
        let mut count = 0;
        let mut water = false;
        let mut uncertain = false;
        while let Some(p) = q.pop_front() {
            count += 1;
            if count > MAX_CELLS {
                return r;
            }
            let (flags, z, _) = map.surface(p).unwrap();
            if marker == 1 {
                r.bridges += usize::from(flags & 8 != 0);
                r.high += usize::from(i16::from(z) - i16::from(base) >= 2);
            }
            let mut edges = 0;
            for (k, &d) in DIRS[..4].iter().enumerate() {
                let next = shift(p, d);
                if !map.atlas.inside(next) {
                    continue;
                }
                let (f, n, _) = map.surface(next).unwrap();
                if f & 4 != 0 {
                    water = true;
                }
                if (flags | f) & 8 == 0 && n.abs_diff(z) > 1 {
                    continue;
                }
                match pass(mode, f, None, true) {
                    Pass::Open(_) => {}
                    Pass::Unknown => {
                        uncertain = true;
                        continue;
                    }
                    Pass::Closed => continue,
                }
                edges |= 1 << k;
                let i = index(next).unwrap();
                if seen[i] != marker {
                    q.push_back(next);
                    seen[i] = marker;
                }
            }
            if marker == 1 && matches!(edges, 5 | 10) {
                r.chokes += 1;
            }
        }
        let Some(goal) = map.atlas.opposite.and_then(index) else {
            break;
        };
        if seen[goal] == marker {
            r.island = Some(marker == 2);
            break;
        }
        if !water || uncertain {
            break;
        }
    }
    r
}

// For distant goals near the other start, octile distance alone can trap a
// bounded search against a cliff. This reverse potential uses static data only.
pub(super) fn potential(map: &Geography) -> Vec<u16> {
    let Some(goal) = map
        .atlas
        .opposite
        .filter(|&p| map.has_terrain() && map.atlas.inside(p))
    else {
        return vec![];
    };
    let mut dist = vec![u16::MAX; N];
    let mut q = VecDeque::from([goal]);
    dist[index(goal).unwrap()] = 0;
    for _ in 0..MAX_CELLS {
        let Some(p) = q.pop_front() else {
            break;
        };
        let (f, z, _) = map.surface(p).unwrap();
        for &delta in &DIRS[..4] {
            let next = shift(p, delta);
            let Some(i) = index(next) else {
                continue;
            };
            if dist[i] != u16::MAX || !map.atlas.inside(next) {
                continue;
            }
            let (b, h, _) = map.surface(next).unwrap();
            if ((f | b) & 8 == 0 && z.abs_diff(h) > 1)
                || !matches!(pass(Mode::Track, b, None, true), Pass::Open(_))
            {
                continue;
            }
            dist[i] = dist[index(p).unwrap()] + 1;
            q.push_back(next);
        }
    }
    dist
}
