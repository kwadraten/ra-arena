//! A controller under a rifle rush can trade a single conversion for
//! immediate area damage. Only the observed deploy action starts a pulse.
use super::*;

pub(super) enum Choice<'a> {
    Fire(&'a serde_json::Value),
    Step(Cell, Option<Intent<'a>>),
}

pub(super) fn offer<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    s: Stats,
    reserved: &mut BTreeSet<&'a str>,
    advance: bool,
    tasks: &Activity,
    cells: &BTreeSet<Cell>,
) -> Option<Choice<'a>> {
    let p = s.psychic_pulse()?;
    if u.category != "infantry" || u.raw["deployed"] == true || t.w.loaded(u) {
        return None;
    }
    let order = t.w.actions(u).find(|a| a["kind"] == "deploy")?;
    let mut victims = Vec::new();
    for e in &t.intel.targets {
        if !e.enemy
            || e.object.category != "infantry"
            || e.stats.air
            || !e.stats.body_known
            || reserved.contains(e.object.id)
            || point(u.pos).distance(point(e.center())) > p.radius + 3 * SCALE
        {
            continue;
        }
        // Charge the weakest edge damage and the top of the five-point
        // visible health band. Immunity and armor come from the warhead.
        let Some(hp) = e.object.hp.filter(|&hp| hp > 0) else {
            continue;
        };
        let damage = i64::from(p.damage(&e.stats)) * i64::from(p.edge);
        if damage >= i64::from(e.stats.full.max(1)) * i64::from((hp + 5).min(100)) {
            victims.push((e.object.id, e.center()));
        }
    }
    // Two ordinary opponents can already swing sides through control.
    // A pulse should do better, even before charging the lost bond.
    let hits = |at| {
        victims
            .iter()
            .filter(move |(_, q)| point(at).distance(point(*q)) <= p.radius)
            .map(|&(id, _)| id)
    };
    if hits(u.pos).take(3).count() == 3 {
        reserved.extend(hits(u.pos));
        return Some(Choice::Fire(order));
    }
    // Trading a safe conversion for a move needs a larger, still visible
    // group. Only consider the short step alongside a friendly gun.
    if !advance || s.primary.infinite || victims.len() < 6 || u.hp.unwrap_or(0) < 70 {
        return None;
    }
    let post =
        t.w.bases
            .iter()
            .filter(|b| {
                b.pos.d(u.pos) <= 25
                    && b.hp.unwrap_or(0) >= 50
                    && b.raw["underConstruction"] != true
                    && !t.intel.knowledge.links.sites.contains(&b.pos)
                    && t.book.profile(**b).guns(false).next().is_some()
            })
            .min_by_key(|b| b.pos.d(u.pos))?;
    // The post can absorb fire even when the grid is down. It contributes
    // no assumed damage. Always yield to armor, special weapons and heroes.
    let mut rifles = Vec::new();
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && u.pos.d(e.center()) <= 81)
    {
        let w = e.stats.primary;
        if e.object.category != "infantry"
            || e.stats.air
            || !e.stats.body_known
            || price(e.stats) > 250
            || w.effect != Effect::Damage
            || !w.ground
            || w.base <= 0
            || w.base > 25
            || w.reload <= 0
            || w.range > 5 * SCALE
            || w.radius > 0
            || w.rad_level > 0
            || w.suicide
        {
            return None;
        }
        rifles.push((e.center(), w.range));
    }
    if rifles
        .iter()
        .filter(|(q, r)| point(*q).distance(point(post.pos)) <= *r + SCALE)
        .take(6)
        .count()
        < 6
    {
        return None;
    }
    let open = |at| {
        !cells.contains(&at)
            && t.map.can_cross(u.pos, at)
            && !t.map.obstruction(at)
            && !tasks.paths.iter().any(|path| path.threatens(at))
            && !t.intel.knowledge.avoid(u.pos, at)
            && !t.w.units.iter().any(|o| o.pos == at)
            && !t.w.targets.values().any(|o| o.pos == at)
            && !t
                .w
                .bases
                .iter()
                .any(|b| crate::construction::covers(b.pos, t.book.profile(*b).footprint, at))
    };
    let transit = u.destination();
    let mut best = None;
    for dx in -2_i32..=2 {
        for dy in -2_i32..=2 {
            let at = Cell(u.pos.0 + dx, u.pos.1 + dy);
            let dist = at.d(u.pos);
            if !(1..=5).contains(&dist) || at.d(post.pos) > 16 || transit.is_some_and(|p| at != p) {
                continue;
            }
            let n = hits(at).count();
            if n < 6 || !open(at) {
                continue;
            }
            // Require a clear intermediate tile as well. A detour would
            // turn the intended two-step move into a charge around cover.
            if dist > 2
                && ![
                    Cell(u.pos.0 + dx.signum(), u.pos.1 + dy.signum()),
                    Cell(at.0 - dx.signum(), at.1 - dy.signum()),
                ]
                .into_iter()
                .any(open)
            {
                continue;
            }
            let exposed = rifles
                .iter()
                .filter(|(q, r)| point(*q).distance(point(at)) <= *r)
                .count();
            if exposed > 2 * n + 1 {
                continue;
            }
            let intent = if transit == Some(at) {
                None
            } else if let Some(action) =
                t.w.actions(u)
                    .find(|a| a["kind"] == "move" && Cell::at(a) == Some(at))
            {
                Some(Intent::Offered(action))
            } else if u.can("march") && t.w.view["exploredTerrain"].is_array() {
                Some(Intent::Route(u, at, false))
            } else {
                continue;
            };
            let score = 4 * n as i32 - 2 * exposed as i32 - dist;
            if best.as_ref().is_none_or(|(s, _, _)| *s < score) {
                best = Some((score, at, intent));
            }
        }
    }
    let (_, at, intent) = best?;
    reserved.extend(hits(at));
    Some(Choice::Step(at, intent))
}
