//! Keep the projected dock tied to its actual provider while a miner
//! works. A harvest receipt never confirms a cleared overlay.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Delivery {
    via: Option<(&'static str, Cell)>,
    next: Option<Cell>,
    resume: Option<Actor>,
}

pub(super) fn operational(t: &Turn, u: Object) -> bool {
    t.book.has_role(u.code, crate::rules::Role::Miner)
        && u.hp.is_some_and(|hp| hp >= 65)
        && u.raw["parasite"] != true
        && t.w
            .bases
            .iter()
            .any(|b| b.hp.is_some_and(|hp| hp > 0) && t.book.deposits_at(u.code, b.code))
}

pub(super) fn worker(t: &Turn, u: Object, resume: bool) -> bool {
    operational(t, u)
        && num(u.raw, "cargo").is_some_and(|load| {
            // Public terrain omits density. A returning worker needs a
            // spare slot beyond a full eleven-bale cell to remove it.
            load == 0 || resume && load > 0 && t.book.profile(u).storage - load >= 12
        })
}

pub(in crate::extension) fn targets(t: &Turn, m: &Investment, goal: Cell) -> BTreeSet<Cell> {
    let mut result = BTreeSet::new();
    if !t.policy.knobs.on("clearance")
        || m.imminent
        || m.recovering().is_some()
        || t.intel.directive.trade.active()
        || t.w.ores.is_empty()
    {
        return result;
    }
    for &u in &t.w.units {
        if !worker(t, u, false) || !safe(t, u.pos) {
            continue;
        }
        for p in
            t.w.actions(u)
                .filter(|o| o["kind"] == "harvest" && text(o, "target").is_empty())
                .filter_map(Cell::at)
        {
            if goal.d(p) <= 16 * 16
                && u.pos.d(p) <= 196
                && t.w.ore_at(p).is_some()
                && safe(t, p)
                && !t.intel.knowledge.avoid(u.pos, p)
            {
                result.insert(p);
            }
        }
    }
    result
}

pub(super) fn queued(t: &Turn, code: &str) -> bool {
    list(t.w.view, "production")
        .iter()
        .any(|q| q["type"] == code && matches!(text(q, "state"), "building" | "ready"))
        || t.w
            .offers
            .iter()
            .any(|o| o["kind"] == "place" && o["type"] == code)
}

pub(super) fn scheduled(t: &Turn, a: &Activity, goal: Cell) -> Option<Site> {
    let chain = &a.extension;
    if chain.goal != Some(goal) || chain.gain <= 0 {
        return None;
    }
    // Work on the next dock while its last provider is being built.
    // Earlier projections have no authority to occupy a miner yet.
    let (&(code, at), prefix) = chain.path.split_last()?;
    let via = match prefix {
        [] => None,
        [link] if queued(t, link.0) => Some(*link),
        _ => return None,
    };
    let paid = queued(t, code) || via.is_some();
    if !paid && chain.request.is_none_or(|(_, item)| item != code) {
        return None;
    }
    let size = t.book.get(code, "building", 0, None).footprint;
    let footprint = Rect { at, size };
    if !REFINERY.contains(&code)
        || !geometry::shape(size)
        || !footprint.cells().all(|p| safe(t, p))
        || !(1..=2).contains(&chain.obstacles.len())
        || !chain
            .obstacles
            .iter()
            .all(|&q| footprint.dist(q) == 0 && t.w.ore_at(q).is_some())
    {
        return None;
    }
    Some(Site {
        goal,
        code,
        footprint,
        cell: chain.obstacles[0],
        queued: paid,
        score: 700,
        delivery: Some(Delivery {
            via,
            next: chain.obstacles.get(1).copied(),
            resume: None,
        }),
    })
}

impl Site {
    pub(super) fn active(self, t: &Turn, a: &Activity, offered: bool) -> bool {
        let Some((bridge, at)) = self.delivery.and_then(|d| d.via) else {
            return queued(t, self.code);
        };
        if offered {
            return true;
        }
        if a.retiring.contains(&at) {
            return false;
        }
        // A paid dock alone cannot replace a lost provider.
        if t.w
            .bases
            .iter()
            .any(|b| b.code == bridge && b.pos == at && b.hp.is_some_and(|hp| hp > 0))
        {
            return queued(t, self.code)
                || a.extension
                    .request
                    .is_some_and(|(_, code)| code == self.code);
        }
        if queued(t, bridge) {
            return !t
                .w
                .offers
                .iter()
                .any(|o| o["kind"] == "place" && o["type"] == bridge)
                || t.w.offers.iter().any(|o| {
                    o["kind"] == "place" && o["type"] == bridge && Cell::at(o) == Some(at)
                });
        }
        false
    }

    pub(super) fn continues(self, id: Actor) -> bool {
        self.delivery.and_then(|d| d.resume) == Some(id)
    }

    pub(super) fn next(self, t: &Turn, actor: Actor) -> Option<Self> {
        let mut delivery = self.delivery?;
        let cell = delivery.next.take()?;
        if t.w.ore_at(cell).is_none() || !safe(t, cell) {
            return None;
        }
        delivery.resume = Some(actor);
        Some(Self {
            delivery: Some(delivery),
            cell,
            ..self
        })
    }
}
