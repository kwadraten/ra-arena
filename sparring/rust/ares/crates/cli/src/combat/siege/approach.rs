//! Very short rally detours. Only borrowed public attack commands can enter
//! the estimator. Ordinary target selection stays untouched on rejection.
use super::*;
use crate::fronts::Role;

pub(in crate::combat) fn distance(
    from: Cell,
    at: Cell,
    size: (i32, i32),
    arcing: bool,
    range: i32,
) -> (i32, i32) {
    let (w, h) = size;
    let dx = (from.0 - at.0) * SCALE + (1 - w) * SCALE / 2;
    let dy = (from.1 - at.1) * SCALE + (1 - h) * SCALE / 2;
    let center = ((i64::from(dx).pow(2) + i64::from(dy).pow(2)) as u64).isqrt() as i32;
    let radius = if arcing { 0 } else { (w + h) * 64 };
    (center, (center - radius - range).max(0))
}

pub(super) fn upper(full: i32, hp: Option<i32>) -> i32 {
    hp.and_then(|pct| crate::calibration::bucket(full, pct))
        .map_or(full, |(_, hi)| hi)
}

fn near(kind: Kind, health: Option<i32>, gap: i32, speed: i32) -> bool {
    matches!(kind, Kind::Factory | Kind::Barracks | Kind::Yard)
        && health.is_some_and(|v| (0..=55).contains(&v))
        && gap <= 2 * SCALE
        && gap <= speed.saturating_mul(64)
}

pub(super) fn safe(choice: breach::Choice, n: usize) -> bool {
    choice.first.is_some()
        && choice.score > 0
        && choice.survivors * 2 > n
        && choice.eta <= 480
        && (choice.score_by_case[1] > 0 || choice.eta <= 240 && choice.loss == 0)
}

/// Leaving center range by one cell can empty a rally member's normal menu.
/// Restore only short candidates. The cached cooldown is unavailable for
/// these omitted actors. Charge one reload, capped at 60 simulation frames.
pub(super) fn join<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    fighters: &mut Vec<Fighter<'a>>,
) -> BTreeSet<Actor> {
    let mut added = BTreeSet::new();
    for (&id, order) in a.assignments.iter().take(80) {
        if order.role != Role::Rally
            || a.occupied.contains(&id)
            || fighters.iter().any(|f| f.id == id)
        {
            continue;
        }
        let Some(u) = t.ids.get(id) else {
            continue;
        };
        if !combatant(t.book, u.code) || u.category != "vehicle" || a.riders.contains_key(&id) {
            continue;
        }
        let stats = t.book.get(
            u.code,
            u.category,
            num(u.raw, "veterancy").unwrap_or(0),
            None,
        );
        let f = Fighter {
            id,
            u,
            stats,
            targets: Vec::new(),
            ready: stats.primary.reload.clamp(0, 60),
            cross: false,
        };
        if let Some(f) = extend(t, a, &f, None) {
            fighters.push(f);
            added.insert(id);
            if added.len() == breach::MAX_UNITS {
                break;
            }
        }
    }
    added
}

pub(super) fn extend<'a>(
    t: &Turn<'_, 'a>,
    a: &Activity,
    f: &Fighter<'a>,
    anchor: Option<Target>,
) -> Option<Fighter<'a>> {
    if a.assignments.get(&f.id)?.role != Role::Rally
        || f.stats.speed <= 0
        || f.u.hp.is_none_or(|hp| hp < 40)
        || f.targets.iter().any(|&x| emergency(f, x))
        || f.targets.len() >= 48
    {
        return None;
    }
    let mut extra = Vec::new();
    for o in t.w.actions(f.u).take(256) {
        if o["kind"] != "attack" {
            continue;
        }
        let Some(e) = t.intel.by_id(text(o, "target")) else {
            continue;
        };
        if !e.stats.building
            && anchor.is_none()
            && emergency(
                f,
                OptionHit {
                    t: e,
                    intent: Intent::Offered(o),
                    h: f.stats.hit(&e.stats),
                    d: point(f.u.pos).distance(point(e.center())),
                    score: 0,
                },
            )
        {
            return None;
        }
        if !e.enemy
            || anchor
                .is_some_and(|anchor| !same_owner(e, anchor) || e.center().d(anchor.center()) > 324)
            || !e.stats.building
            || e.chain < -e.value
            || a.assault_sites.contains(&e.center())
            || f.targets.iter().any(|c| c.t.object.id == e.object.id)
        {
            continue;
        }
        let h = f.stats.hit(&e.stats);
        let (d, gap) = distance(
            f.u.pos,
            e.center(),
            e.stats.footprint,
            f.stats.primary.arcing,
            h.range,
        );
        if d < h.min
            || !near(class(t.book, e), e.object.hp, gap, f.stats.speed)
            || gap > 0 && t.intel.knowledge.avoid(f.u.pos, e.center())
        {
            continue;
        }
        let c = OptionHit {
            t: e,
            intent: Intent::Offered(o),
            h,
            d: point(f.u.pos).distance(point(e.center())),
            score: e.priority(),
        };
        if usable(f, c)
            && pursuit::Duty::for_actor(t, a, f.id, f.stats).is_none_or(|d| d.extra(t, a, f, c))
        {
            extra.push(c);
            if extra.len() >= 3 || f.targets.len() + extra.len() >= 48 {
                break;
            }
        }
    }
    if extra.is_empty() {
        return None;
    }
    let mut targets = f.targets.clone();
    targets.extend(extra);
    Some(Fighter {
        id: f.id,
        u: f.u,
        stats: f.stats,
        targets,
        ready: f.ready,
        cross: f.cross,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_edge_reachable_from_rally_but_not_distant_or_arcing() {
        let gap = |p, arc| distance(p, Cell(38, 70), (3, 5), arc, 5 * SCALE).1;
        assert_eq!(gap(Cell(40, 77), false), 0);
        assert!(gap(Cell(40, 77), true) > 0);
        assert!(near(Kind::Factory, Some(35), gap(Cell(40, 77), false), 12));
        assert!(!near(Kind::Factory, Some(35), gap(Cell(40, 82), false), 12));
        assert!(!near(Kind::Factory, Some(35), SCALE, 2));
        assert!(!near(Kind::Factory, None, 0, 12));
        assert!(!near(Kind::Yard, Some(85), 0, 12));
        assert!(!near(Kind::Defense, Some(10), 0, 12));
    }
    #[test]
    fn single_observation_is_not_a_commitment() {
        let mut c = breach::Choice {
            eta: 32,
            score: 240,
            score_by_case: [240; 3],
            survivors: 1,
            ..Default::default()
        };
        assert!(!safe(c, 1));
        c.first = Some(0);
        assert!(safe(c, 1));
        c.eta = 481;
        assert!(!safe(c, 1));
        c.eta = 240;
        c.score_by_case[1] = -400;
        c.loss = 400;
        assert!(!safe(c, 1));
        assert_eq!(upper(1000, Some(36)), 1000);
    }
    #[test]
    fn positive_average_does_not_justify_long_exposure() {
        let mut c = breach::Choice {
            first: Some(0),
            eta: 320,
            survivors: 3,
            score: 100,
            score_by_case: [1000, -100, -100],
            ..Default::default()
        };
        assert!(!safe(c, 3));
        c.score_by_case[1] = 100;
        assert!(safe(c, 3));
        c.survivors = 1;
        assert!(!safe(c, 3));
        assert_eq!(upper(1000, Some(35)), 399);
        assert_eq!(upper(1000, Some(0)), 49);
        assert_eq!(upper(1000, None), 1000);
    }
}
