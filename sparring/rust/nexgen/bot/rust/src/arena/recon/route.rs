//! One flood from the scout finds both a reachable observation post and
//! the way out of danger. Never choose a distant target by Euclidean range
//! and leave the engine to route through an observed firing line.
use super::*;
use crate::nav::DIR;
use terrain::ix;

const N: usize = 512 * 512;

// A summed-area table makes the gain at a possible observation post O(1).
// The inscribed square is conservative; a blind cell matters even if the
// scout cannot stand on it (water, cliffs, buildings).
fn gain_map(t: &Terrain, map: &PublicMap) -> Vec<i32> {
    let mut sum = vec![0; N];
    for p in t.dark_cells() {
        sum[ix(p)] = 1;
    }
    for &p in t.minerals.keys() {
        if t.unexplored(p) {
            sum[ix(p)] += 2;
        }
    }
    for p in map.starts.iter().chain(map.tech.iter().map(|(_, p)| p)) {
        if t.unexplored(*p) {
            sum[ix(*p)] += 36;
        }
    }
    for y in 0..512 {
        let mut row = 0;
        for x in 0..512 {
            let i = y * 512 + x;
            row += sum[i];
            sum[i] = row + if y == 0 { 0 } else { sum[i - 512] };
        }
    }
    sum
}

fn gain(sum: &[i32], (x, y): Pos, r: i32) -> i32 {
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 {
            0
        } else {
            sum[ix((x.min(511), y.min(511)))]
        }
    };
    at(x + r, y + r) - at(x - r - 1, y + r) - at(x + r, y - r - 1) + at(x - r - 1, y - r - 1)
}

#[derive(Debug)]
pub(super) struct Route {
    pub post: Pos,
    pub waypoint: Pos,
    pub evade: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Goal<'a> {
    Explore(Option<Pos>, &'a [u8]),
    Shore(&'a BTreeMap<Pos, i32>),
    Escape(Pos),
}

// The predicted disk can include a cliff or a hidden corner that the
// actual sight mask never reveals. Repeating the same observation cannot
// help. Keep these cells available for transit, escape and yard surveys.
#[derive(Default)]
pub(super) struct Survey(Vec<u8>);

impl Survey {
    pub(super) fn visit(&mut self, p: Pos, sight: i32) {
        if !view::valid(p) {
            return;
        }
        if self.0.is_empty() {
            self.0.resize(N, 0);
        }
        let entry = &mut self.0[ix(p)];
        *entry = (*entry).max(sight.clamp(1, 255) as u8);
    }

    pub(super) fn explore(&self, prior: Option<Pos>) -> Goal<'_> {
        Goal::Explore(prior, &self.0)
    }
}

pub(super) fn step(t: &Terrain, start: Pos, a: Pos, b: Pos, travel: Travel) -> bool {
    travel == Travel::Air
        || t.adjacent_from(a, b, travel == Travel::Sea, a == start) && !t.occupied.contains(&b)
}

pub(super) fn find(
    t: &Terrain,
    map: &PublicMap,
    start: Pos,
    travel: Travel,
    sight: i32,
    goal: Goal,
    dangers: &BTreeMap<Pos, Zone>,
) -> Option<Route> {
    if !t.playable(start) {
        return None;
    }
    let mut risk = vec![0u16; N];
    for (&(x, y), z) in dangers {
        let r = z.radius;
        for dy in -r..=r {
            for dx in -r..=r {
                let p = (x + dx, y + dy);
                if view::valid(p) && dx * dx + dy * dy <= r * r {
                    let depth = 1 + r * r - dx * dx - dy * dy;
                    risk[ix(p)] = risk[ix(p)].saturating_add(depth as u16);
                }
            }
        }
    }
    let evade = risk[ix(start)] > 0;
    // During an interception, looking for new information can send a scout
    // along a firing line instead of taking the short path out of range.
    let (prior, surveyed, posts, heading) = match goal {
        Goal::Explore(prior, visited) => (prior, visited, None, (0, 0)),
        Goal::Shore(posts) => (None, &[][..], Some(posts), (0, 0)),
        Goal::Escape(heading) => (None, &[][..], None, heading),
    };
    // Clearance and the first reachable safe layer take precedence. Use
    // momentum only to break ties, so it can never keep us running into fire.
    let forward = |p: Pos| (p.0 - start.0) * heading.0 + (p.1 - start.1) * heading.1;
    if !evade && posts.is_some_and(|v| v.is_empty()) {
        return None;
    }
    let sum = (!evade && posts.is_none()).then(|| gain_map(t, map));
    let radius = (sight * 7 / 10).max(1);
    let mut queue = vec![start];
    let mut parent = vec![u8::MAX; N];
    parent[ix(start)] = 8;
    let (mut first, mut steps) = (0, 0);
    let mut best = None;
    let mut exit = None;
    while first < queue.len() {
        let end = queue.len();
        for i in first..end {
            let p = queue[i];
            let danger = risk[ix(p)];
            if steps > 0 {
                if evade && danger < risk[ix(start)] {
                    // Get out first even in a fully explored cul-de-sac.
                    let key = (danger, steps, -forward(p), p);
                    if exit.is_none_or(|old| key < old) {
                        exit = Some(key)
                    }
                }
                // The last one or two cells can reveal a sliver of shore.
                // Skipping short legs makes two distant posts trade places
                // each time the scout nearly reaches one of them.
                let can_stop = if evade {
                    steps >= 3
                } else {
                    surveyed.get(ix(p)).is_none_or(|&r| i32::from(r) < sight)
                };
                if danger == 0 && can_stop {
                    let value = if let Some(sum) = &sum {
                        let info = gain(sum, p, radius);
                        let check = prior.is_some_and(|a| dist(p, a) <= radius * radius);
                        // A start on dry land can be outside the entire sea
                        // component. Prioritize new sight along that coast.
                        let beach = if travel == Travel::Sea && info > 0 && t.unexplored(p) {
                            prior.map_or(0, |a| (28 * 28 - dist(p, a)).max(0))
                        } else {
                            0
                        };
                        (info > 0 || check).then_some(
                            (info + beach + if check { 5000 } else { 0 }) * 1000 / (steps + 10),
                        )
                    } else if !evade {
                        posts
                            .and_then(|v| v.get(&p))
                            .map(|count| count * 1000 / (steps + 10))
                    } else {
                        // Stop at the first safe breadth-first layer. Among
                        // equal length exits prefer more clearance from fire.
                        dangers
                            .iter()
                            .map(|(&c, z)| dist(p, c) - z.radius * z.radius)
                            .min()
                    };
                    if let Some(value) = value {
                        let key = (value, -steps, forward(p), p);
                        if best.is_none_or(|old| key > old) {
                            best = Some(key)
                        }
                    }
                }
            }
            for (d, &(dx, dy)) in DIR.iter().enumerate() {
                let q = (p.0 + dx, p.1 + dy);
                if !t.playable(q) || parent[ix(q)] != u8::MAX || !t.known(q) {
                    continue;
                }
                if !step(t, start, p, q, travel) {
                    continue;
                }
                // A surrounded scout may leave a risk zone, never re-enter one.
                if risk[ix(q)] > danger {
                    continue;
                }
                parent[ix(q)] = d as u8;
                queue.push(q);
            }
        }
        if evade && best.is_some() {
            break;
        }
        if best.is_some_and(|(v, _, _, _)| v >= 5_000_000 / (steps + 10)) {
            break;
        }
        first = end;
        steps += 1;
    }
    let post = best
        .map(|(_, _, _, p)| p)
        .or_else(|| exit.map(|(_, _, _, p)| p))?;
    let mut p = post;
    let mut path = vec![];
    while p != start {
        path.push(p);
        let (dx, dy) = DIR[parent[ix(p)] as usize];
        p = (p.0 - dx, p.1 - dy);
    }
    // Issue a short, safe straight leg. This also limits overshoot when
    // the next observation reveals an enemy around a corner.
    let waypoint = path
        .iter()
        .rev()
        .take(12)
        .copied()
        .filter(|&q| {
            straight(start, q, |a, b| {
                risk[ix(b)] <= risk[ix(a)] && step(t, start, a, b, travel)
            })
        })
        .last()?;
    Some(Route {
        post,
        waypoint,
        evade,
    })
}

pub(super) fn straight(a: Pos, b: Pos, mut ok: impl FnMut(Pos, Pos) -> bool) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let steps = dx.abs().max(dy.abs());
    let mut prev = a;
    for i in 1..=steps {
        let point = |v: i32| (v * i) as f64 / steps as f64;
        let p = (
            a.0 + point(dx).round() as i32,
            a.1 + point(dy).round() as i32,
        );
        if !ok(prev, p) {
            return false;
        }
        prev = p;
    }
    true
}
