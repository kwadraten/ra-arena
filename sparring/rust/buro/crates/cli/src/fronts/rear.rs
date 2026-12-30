//! Keep the wounded behind a defended district. Recovery, transport,
//! temporary control and declared base trades retain their original leases.
use super::*;
use std::collections::BTreeSet;
const REAR: usize = 6;

fn support(t: &Turn, m: &Member, point: Cell) -> bool {
    !t.map.has_terrain() || t.intel.directive.operation.connected(m.u.pos, point)
}
fn anchor(t: &Turn, m: &Member) -> Option<(Cell, bool)> {
    let mut best = None;
    for &b in
        t.w.bases
            .iter()
            .filter(|b| b.pos.d(m.u.pos) <= 18 * 18)
            .take(64)
    {
        if !support(t, m, b.pos) {
            continue;
        }
        let s = t.book.profile(b);
        let service = s.repair && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0));
        let worth = if service {
            16
        } else if t.book.kind(b.code) == Kind::ConYard {
            9
        } else if matches!(t.book.kind(b.code), Kind::Factory | Kind::Refinery) {
            4
        } else {
            continue;
        };
        let score = withdraw::exposed(t, b.pos, m.s) / 200 + b.pos.d(m.u.pos).isqrt() - worth;
        let key = (score, b.pos, service);
        if best.is_none_or(|prior| key < prior) {
            best = Some(key);
        }
    }
    best.map(|(_, p, r)| (p, r))
}
fn rear(
    t: &Turn,
    m: &Member,
    hub: Cell,
    service: bool,
    used: &BTreeSet<Cell>,
    old: Option<Cell>,
) -> Option<Cell> {
    let danger = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(hub) <= 36 * 36)
        .filter(|e| e.stats.hit(&m.s).damage > 0)
        .min_by_key(|e| e.center().d(hub))
        .map_or_else(
            || t.intel.directive.objective.unwrap_or(t.w.rally),
            |e| e.center(),
        );
    let dx = (hub.0 - danger.0).signum();
    let dy = (hub.1 - danger.1).signum();
    let radius = if service { 4 } else { 6 };
    let old = old.filter(|&p| p.d(hub) <= 100);
    [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ]
    .into_iter()
    .map(|(x, y)| Cell(hub.0 + x * radius, hub.1 + y * radius))
    .chain(old)
    .filter(|&p| {
        !used.contains(&p)
            && t.map.atlas.inside(p)
            && t.map.walk(p)
            && support(t, m, p)
            && !t.intel.knowledge.avoid(m.u.pos, p)
            && !t.w.bases.iter().any(|b| b.pos.d(p) < 12)
            && t.w.ore_at(p).is_none()
    })
    .min_by_key(|&p| {
        let rearward = (p.0 - hub.0) * dx + (p.1 - hub.1) * dy;
        let shift = if old == Some(p) { 0 } else { 8 };
        let risk = t
            .intel
            .directive
            .operation
            .ownership(p)
            .map_or(0, |(_, v)| v);
        (
            withdraw::exposed(t, p, m.s),
            risk / 400 + shift + m.u.pos.d(p).isqrt() - rearward * 2,
            p,
        )
    })
}

impl Commander {
    /// Remove these members before counting available interceptors or
    /// picking squad leaders. A free shot can help defend the actual asset,
    /// but its station is pinned so it cannot develop into a chase.
    pub(super) fn shelter(
        &self,
        t: &Turn,
        a: &mut Activity,
        members: &mut Vec<Member>,
    ) -> BTreeMap<Actor, Assignment> {
        let mut posts = BTreeMap::new();
        if !t.policy.knobs.on("campaign-search")
            || !t.policy.knobs.on("disengage")
            || !t.policy.knobs.on("wounded-rear")
            || t.intel.directive.phase == Phase::Finish
            || t.intel.directive.operation.rush_defense.is_some()
            || t.intel.directive.phase == Phase::Contain
            || t.intel.directive.local_pressure > 0
            || members.len() >= 6
        {
            return posts;
        }
        let mut used = BTreeSet::new();
        members.retain(|m| {
            if m.u.category != "vehicle"
                || m.u.hp.is_none_or(|hp| hp >= 30)
                || a.riders.contains_key(&m.id)
                || a.occupied.contains(&m.id)
                || a.psychic.contains_key(&m.id)
                || t.intel.directive.trade.force.contains(&m.id)
            {
                return true;
            }
            let Some((hub, service)) = anchor(t, m) else {
                return true;
            };
            if self.retreat.returning(m.id) && hub.d(m.u.pos) > 12 * 12 {
                return true;
            }
            if let Some((_, target)) = site_response(t, m.u, m.s)
                && t.intel.targets.iter().any(|e| {
                    e.enemy
                        && e.center() == target
                        && point(m.u.pos).distance(point(target)) <= m.s.hit(&e.stats).range
                })
            {
                let mut o = Assignment::new(Role::Intercept, m.u.pos, 0, REAR);
                o.focus = Some(target);
                o.station = Some(m.u.pos);
                posts.insert(m.id, o);
                a.events.push("column_rear_shot");
                return false;
            }
            let old = self
                .stable
                .get(&m.id)
                .filter(|q| q.0 == Role::Withdraw && q.1 == REAR)
                .map(|q| q.2);
            let p = rear(t, m, hub, service, &used, old).unwrap_or(m.u.pos);
            used.insert(p);
            let mut o = Assignment::new(Role::Withdraw, p, 0, REAR);
            o.station = Some(p);
            posts.insert(m.id, o);
            a.events.push(if service {
                "column_service_rear"
            } else {
                "column_wounded_rear"
            });
            false
        });
        posts
    }
}
