//! Fights an infantry rush as one body. Losses follow the square of the guns
//! that actually fire, so a screen spread over twenty cells dies in detail to
//! an equal crowd. Soldiers share cells three at a time, wait beside the
//! forward sentry, and all step in together once the odds at the contact are
//! acceptable.
use super::*;

/// Below this size there is nothing to mass.
const BODY: usize = 4;
/// Contact distance, in cells, from the post or from any own structure.
const REACH: i32 = 9;
/// The same with guns. Soldiers never leave their field of fire.
const COVER: i32 = 5;
/// Ranks behind the foremost gun that still hold soldiers, and the reach of
/// the line to each side.
const RANKS: i32 = 4;
const WING: i32 = 8;
/// Enemies this close to the first one can shoot back at once.
const CLUSTER: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    Hold,
    Charge,
}

/// `own` and `foe` are linear strengths, whose squares decide the outcome.
/// `gap` is the distance from the enemy to the battery or to a structure.
fn stance(own: i64, foe: i64, gap: i32, guns: bool) -> Stance {
    if foe <= 0 || gap > if guns { COVER } else { REACH } {
        return Stance::Hold;
    }
    // Whoever walks fights in a file, and leaves the cover of the battery.
    // Only a clear surplus pays for that. Without guns there is no cover to
    // lose, and waiting idles the rear ranks.
    let surplus = own * 2 >= foe * 3;
    if surplus || !guns && gap <= 5 {
        Stance::Charge
    } else {
        Stance::Hold
    }
}

/// Radius of a disc that seats the body with three soldiers per cell.
fn radius(n: usize) -> i32 {
    (n as i32).isqrt() / 2 + 1
}

/// Strength of one unit against `other`: root of damage rate times body.
pub(super) fn power(s: Stats, hp: i32, other: &Stats) -> i64 {
    (crate::valuation::output(s, other) * i64::from(s.full.max(1)) * i64::from(hp.clamp(1, 100))
        / 100)
        .max(0)
        .isqrt()
}

/// Places in line with the guns, cheapest first. Rifles reach less far than
/// guns. Soldiers who stand ahead of them keep the enemy out of the guns'
/// range, and those far behind only watch. Without contact the line forms
/// beside the foremost gun, in contact it bends to where rifles reach.
fn line(
    guns: &[Cell],
    toward: Cell,
    foes: &[Cell],
    reach: i32,
    free: &dyn Fn(Cell) -> bool,
) -> Vec<(i32, Cell)> {
    let Some(&base) = guns.first() else {
        return Vec::new();
    };
    let (dx, dy) = (f64::from(toward.0 - base.0), f64::from(toward.1 - base.1));
    let len = dx.hypot(dy).max(1.0);
    let ahead = |p: Cell| f64::from(p.0 - base.0) * dx / len + f64::from(p.1 - base.1) * dy / len;
    let aside = |p: Cell| f64::from(p.0 - base.0) * dy / len - f64::from(p.1 - base.1) * dx / len;
    let n = guns.len() as f64;
    let front = guns.iter().map(|g| ahead(*g)).fold(f64::MIN, f64::max);
    let middle = guns.iter().map(|g| aside(*g)).sum::<f64>() / n;
    let mut out = Vec::new();
    for x in -14..=14 {
        for y in -14..=14 {
            let p = Cell(base.0 + x, base.1 + y);
            let rank = (front - ahead(p)).round() as i32;
            let wing = (aside(p) - middle).abs().round() as i32;
            if !(-1..=RANKS).contains(&rank) || wing > WING || !free(p) {
                continue;
            }
            let mut cost = rank.max(0) * 3 + i32::from(rank < 0) * 2 + wing;
            if let Some(d) = foes.iter().map(|f| f.d(p)).min() {
                cost += (d.isqrt() - reach).max(0) * 4;
            }
            out.push((cost, p));
        }
    }
    out.sort_unstable();
    out
}

pub(super) struct Mass {
    pub(super) stations: BTreeMap<Actor, Cell>,
    pub(super) charge: Option<Cell>,
    /// Targets out of reach that are not worth leaving the guns for.
    pub(super) beyond: Vec<String>,
}

pub(super) fn plan(
    t: &Turn,
    members: &[Member],
    def: crate::operations::RushDefense,
) -> Option<Mass> {
    if !t.policy.knobs.on("mass-defense") {
        return None;
    }
    let body = members
        .iter()
        .filter(|m| m.u.category == "infantry" && m.s.primary.base > 0 && m.s.primary.range > 0)
        .collect::<Vec<_>>();
    if body.len() < BODY {
        return None;
    }
    // Next to a desolator nobody stands without a roof.
    let front = eruption::carriers(t);
    if !front.is_empty() {
        let places = eruption::shelter(t, &front, def.toward, body.len().div_ceil(2));
        let stations = body
            .iter()
            .filter(|m| !m.s.rad_immune())
            .enumerate()
            .filter(|_| !places.is_empty())
            .map(|(i, m)| (m.id, places[i % places.len()]))
            .collect();
        return Some(Mass {
            stations,
            charge: None,
            beyond: Vec::new(),
        });
    }
    let hostile = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0 && !e.stats.building && !e.stats.air && !e.stats.naval)
        .take(96)
        .collect::<Vec<_>>();
    // Only a crowd of soldiers is fought this way. Splash and treads punish it.
    let foot = hostile
        .iter()
        .filter(|e| e.object.category == "infantry")
        .count();
    if foot * 3 < hostile.len() * 2 {
        return None;
    }
    let guns =
        t.w.bases
            .iter()
            .filter(|b| b.pos.d(t.w.home) <= 24 * 24)
            .filter_map(|b| Some((b, crate::shelters::armed(t, *b)?)))
            .collect::<Vec<_>>();
    let heart = {
        let n = body.len() as i32;
        let sum = body
            .iter()
            .fold(Cell(0, 0), |s, m| Cell(s.0 + m.u.pos.0, s.1 + m.u.pos.1));
        Cell(sum.0 / n, sum.1 / n)
    };
    let post = guns
        .iter()
        .map(|x| x.0)
        .min_by_key(|b| {
            let friends = guns.iter().filter(|g| g.0.pos.d(b.pos) <= 25).count();
            // The gun nearest to the body, since moving it costs volleys.
            (Reverse(friends), b.pos.d(heart), b.pos)
        })
        .map(|b| {
            // Behind the guns, so that the crowd must enter their range to
            // reach the soldiers.
            let away = Cell(
                (b.pos.0 - def.toward.0).signum(),
                (b.pos.1 - def.toward.1).signum(),
            );
            // The whole disc stays there. Riflemen shoot less far than guns,
            // so whoever attacks its front rank stands in front of the guns.
            let deep = radius(body.len()) * if away.0 != 0 && away.1 != 0 { 3 } else { 4 } / 4;
            (1..=deep.max(1))
                .rev()
                .map(|n| Cell(b.pos.0 + away.0 * n, b.pos.1 + away.1 * n))
                .find(|p| t.map.walk(*p))
                .unwrap_or(b.pos)
        })
        .unwrap_or(def.anchor);
    let site = |p: Cell| {
        let near = t.w.bases.iter().map(|b| b.pos.d(p)).min();
        near.map_or(i32::MAX, |d| d.isqrt())
    };
    // With guns only their field of fire counts.
    let cover = guns
        .iter()
        .map(|g| g.0.pos)
        .filter(|p| p.d(post) <= 10 * 10)
        .collect::<Vec<_>>();
    let gap = |p: Cell| {
        cover
            .iter()
            .map(|g| g.d(p).isqrt())
            .min()
            .unwrap_or_else(|| p.d(post).isqrt().min(site(p)))
    };
    let first = hostile
        .iter()
        .min_by_key(|e| (gap(e.center()), e.object.id));
    // Once shots are exchanged at one edge of the body, the rest of it must
    // not watch from behind, whatever the odds. With guns the line itself
    // bends toward the contact.
    let struck = hostile
        .iter()
        .filter(|e| {
            let reach = e.stats.primary.range / SCALE + 1;
            guns.is_empty() && body.iter().any(|m| m.u.pos.d(e.center()) <= reach * reach)
        })
        .min_by_key(|e| (e.center().d(heart), e.object.id));
    let mut charge = None;
    if let Some(struck) = struck {
        charge = Some(struck.center());
    } else if let Some(first) = first {
        let at = first.center();
        let near = hostile
            .iter()
            .filter(|e| e.center().d(at) <= CLUSTER * CLUSTER)
            .collect::<Vec<_>>();
        let sample = body[0].s;
        let foe = near
            .iter()
            .map(|e| power(e.stats, e.object.hp.unwrap_or(100), &sample))
            .sum::<i64>();
        let own = body
            .iter()
            .filter(|m| m.u.pos.d(at) <= 14 * 14)
            .map(|m| power(m.s, m.u.hp.unwrap_or(100), &first.stats))
            .chain(guns.iter().filter_map(|&(g, s)| {
                let reach = s.primary.range / SCALE + 1;
                (g.pos.d(at) <= reach * reach).then(|| power(s, g.hp.unwrap_or(100), &first.stats))
            }))
            .sum::<i64>();
        if stance(own, foe, gap(at), !guns.is_empty()) == Stance::Charge {
            charge = Some(at);
        }
    }
    let beyond = hostile
        .iter()
        .filter(|e| !guns.is_empty() && gap(e.center()) > COVER)
        .map(|e| e.object.id.to_owned())
        .collect::<Vec<_>>();
    let mut stations = BTreeMap::new();
    if let Some(at) = charge {
        for m in &body {
            stations.insert(m.id, at);
        }
        return Some(Mass {
            stations,
            charge,
            beyond,
        });
    }
    let safe = |p: Cell| {
        t.map.atlas.inside(p)
            && t.map.walk(p)
            && !t.map.obstruction(p)
            && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
    };
    if !cover.is_empty() {
        let close = hostile
            .iter()
            .map(|e| e.center())
            .filter(|p| gap(*p) <= 12)
            .collect::<Vec<_>>();
        let toward = if close.is_empty() {
            def.toward
        } else {
            let n = close.len() as i32;
            Cell(
                close.iter().map(|p| p.0).sum::<i32>() / n,
                close.iter().map(|p| p.1).sum::<i32>() / n,
            )
        };
        let reach = body[0].s.primary.range / SCALE;
        let mut seats = line(&cover, toward, &close, reach, &safe);
        let mut taken: BTreeMap<Cell, usize> = BTreeMap::new();
        let mut late = Vec::new();
        // Whoever stands in the line and has a target stays. Every step
        // costs shots.
        for m in &body {
            let n = taken.entry(m.u.pos).or_default();
            let target = close.iter().any(|p| p.d(m.u.pos) <= reach * reach);
            let placed = seats
                .iter()
                .position(|(_, p)| *p == m.u.pos)
                .is_some_and(|i| target || close.is_empty() && i * 3 <= body.len() + 6);
            if placed && *n < 3 {
                *n += 1;
                stations.insert(m.id, m.u.pos);
            } else {
                late.push(m);
            }
        }
        seats.retain(|(_, p)| t.w.bases.iter().all(|b| b.pos != *p));
        for m in late {
            let best = seats
                .iter()
                .filter(|(_, p)| taken.get(p).copied().unwrap_or(0) < 3)
                .min_by_key(|(cost, p)| (cost * 2 + p.d(m.u.pos).isqrt(), *p));
            let p = best.map_or(post, |x| x.1);
            *taken.entry(p).or_default() += 1;
            stations.insert(m.id, p);
        }
        return Some(Mass {
            stations,
            charge,
            beyond,
        });
    }
    let r = radius(body.len());
    let mut seats = Vec::new();
    for x in -r..=r {
        for y in -r..=r {
            let p = Cell(post.0 + x, post.1 + y);
            if p.d(post) <= r * r
                && t.map.atlas.inside(p)
                && t.map.walk(p)
                && !t.map.obstruction(p)
                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            {
                seats.push(p);
            }
        }
    }
    if seats.is_empty() {
        return None;
    }
    seats.sort_unstable_by_key(|p| (p.d(def.toward), *p));
    let mut taken: BTreeMap<Cell, usize> = BTreeMap::new();
    let mut late = Vec::new();
    for m in &body {
        let n = taken.entry(m.u.pos).or_default();
        if seats.contains(&m.u.pos) && *n < 3 {
            *n += 1;
            stations.insert(m.id, m.u.pos);
        } else {
            late.push(m);
        }
    }
    for m in late {
        let p = seats
            .iter()
            .copied()
            .find(|p| taken.get(p).copied().unwrap_or(0) < 3)
            .unwrap_or(post);
        *taken.entry(p).or_default() += 1;
        stations.insert(m.id, p);
    }
    Some(Mass {
        stations,
        charge,
        beyond,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_carrier_does_not_join_its_own_shelter_line() {
        use crate::fronts::tests::{base, unit, with_map};
        let mut v = base();
        let mut crew = (0..4)
            .map(|i| unit(i, "E2", 5, 16 + i as i32))
            .collect::<Vec<_>>();
        let mut carrier = unit(4, "DESO", 14, 19);
        carrier["category"] = json!("infantry");
        crew.push(carrier);
        v["units"] = json!(crew);
        with_map(&v, &[], |source| {
            let book = crate::rules::tests::compile(
                "[InfantryTypes]\n4=E2\n5=DESO\n[E2]\nSpeed=4\nPrimary=Gun\n\
                 [DESO]\nSpeed=4\nPrimary=Gun\nSecondary=Zone\nDeployer=yes\nDeployFire=yes\nImmuneToRadiation=yes\n\
                 [Zone]\nDamage=1\nRange=1\nROF=60\nRadLevel=500\nWarhead=Rad\n[Rad]\nRadiation=yes\nCellSpread=10",
            );
            let t = Turn {
                book: &book,
                ..*source
            };
            let a = Activity::default();
            let members = Member::ground(&t, &a).collect::<Vec<_>>();
            let def = crate::operations::RushDefense {
                anchor: t.w.home,
                focus: None,
                toward: Cell(40, 19),
            };
            let mass = plan(&t, &members, def).unwrap();
            assert_eq!(members.len(), 5);
            assert_eq!(mass.stations.len(), 4);
            assert!(!mass.stations.contains_key(&t.ids.id(t.w.units[4])));
        });
    }

    #[test]
    fn a_distant_or_absent_enemy_never_draws_the_body_out() {
        assert_eq!(stance(100, 0, 0, true), Stance::Hold);
        assert_eq!(stance(900, 10, REACH + 1, true), Stance::Hold);
    }

    #[test]
    fn equal_columns_are_awaited_under_the_guns() {
        assert_eq!(stance(100, 100, 3, true), Stance::Hold);
        assert_eq!(stance(149, 100, 3, true), Stance::Hold);
        assert_eq!(stance(150, 100, COVER, true), Stance::Charge);
        assert_eq!(stance(900, 100, COVER + 1, true), Stance::Hold);
        assert_eq!(stance(150, 100, REACH, false), Stance::Charge);
    }

    #[test]
    fn without_guns_contact_forces_the_fight() {
        assert_eq!(stance(10, 100, 5, false), Stance::Charge);
        assert_eq!(stance(10, 100, 6, false), Stance::Hold);
    }

    #[test]
    fn the_line_keeps_the_enemy_inside_the_range_of_the_guns() {
        let guns = [Cell(45, 85), Cell(46, 86), Cell(47, 86)];
        let foe = Cell(60, 70);
        let seats = line(&guns, foe, &[], 4, &|_| true);
        // Forty soldiers fit without leaving the guns on any side.
        let first = &seats[..14];
        for (_, p) in first {
            let ahead = (p.0 - 47) - (p.1 - 86);
            assert!(ahead <= 2, "{p:?}");
            assert!(guns.iter().any(|g| g.d(*p) <= 49), "{p:?}");
        }
        // An enemy on one wing draws the line there, but not past the guns.
        let bent = line(&guns, foe, &[Cell(54, 84)], 4, &|_| true);
        let right = |s: &[(i32, Cell)]| s[..14].iter().map(|x| x.1.0).sum::<i32>();
        assert!(right(&bent) > right(&seats));
        assert!(line(&[], foe, &[], 4, &|_| true).is_empty());
        assert!(line(&guns, foe, &[], 4, &|_| false).is_empty());
    }

    #[test]
    fn the_disc_seats_everyone_without_spreading() {
        for n in [4_usize, 12, 38, 60] {
            let r = radius(n);
            let cells = (-r..=r)
                .flat_map(|x| (-r..=r).map(move |y| (x, y)))
                .filter(|(x, y)| x * x + y * y <= r * r)
                .count();
            assert!(cells * 3 >= n, "{n}");
        }
        assert!(radius(38) <= 4);
    }
}
