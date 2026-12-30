//! One home defence assessment for the fleet, the hiring decision and
//! the budget. Contact at a distant oil well need not be a landing here.
use super::*;
use buro_tasks::Actor;
#[cfg(test)]
mod tests;

/// The same local purchase runs through the national lists and the regular
/// harbour. A ship sighting cannot count as a soldier on our ground.
#[derive(Clone, Copy)]
pub(super) struct Watch {
    pub code: &'static str,
    pub queued: bool,
}

const WATCH: u8 = 244;
const RANK: i32 = 9;

impl Watch {
    pub(super) fn bid(self) -> Option<(u8, &'static str)> {
        (!self.queued).then_some((WATCH, self.code))
    }

    pub(super) fn rank(self, code: &str) -> Option<i32> {
        (code == self.code).then_some(RANK)
    }

    pub(super) fn nominate(self, bids: &mut nominations::Procurement) {
        if let Some((priority, code)) = self.bid() {
            bids.ask(code, priority, RANK);
        } else {
            bids.admit(self.code, RANK);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::economy) struct Shore {
    pub(super) landed: bool,
    pub(super) armour: usize,
    pub(super) overrun: bool,
    pub(super) near_vehicle: bool,
    pub(super) near_infantry: bool,
    pub(super) watch: Option<Watch>,
    cover: ShoreCover,
}

impl Assessment {
    pub(super) fn shore(&self, t: &Turn) -> Shore {
        *self.shore.get_or_init(|| Shore::observe(t))
    }

    pub(crate) fn shore_cover(&self, t: &Turn) -> ShoreCover {
        self.shore(t).cover
    }

    /// A patrol or an oil claim normally takes precedence over more guards.
    /// Release the barracks only for an actual landing and a usable local line.
    /// The usual ledger still owns pending requests, price and queue capacity.
    pub(in crate::economy) fn shore_recruit(
        &self,
        t: &Turn,
        links: &crate::knowledge::YardLinks,
        code: &str,
        bids: &mut nominations::Procurement,
    ) {
        if !t.policy.knobs.on("beach-watch")
            || !self.shore(t).near_infantry
            || !served(t, links.barracks, |b| {
                b.hp != Some(0)
                    && b.raw["underConstruction"] != true
                    && b.raw["online"] != false
                    && (t.map.land_reachable(b.pos) || b.pos.d(t.w.home) <= REACH * REACH)
                    && t.intel.directive.operation.land_link(b.pos, t.w.home) != Some(false)
            })
        {
            return;
        }
        let recruit = |row: &Value| row["category"] == "infantry" && row["type"] == code;
        if list(t.w.view, "production").iter().any(recruit) {
            bids.admit(code, 5);
        } else if t
            .w
            .offers
            .iter()
            .any(|a| a["kind"] == "produce" && recruit(a))
        {
            bids.ask(code, 248, 5);
        }
    }
}

impl Shore {
    fn observe(t: &Turn) -> Self {
        let mut shore = Self::default();
        let mut defended_by_foot = 0;
        for target in &t.intel.targets {
            if !target.enemy
                || target.object.hp == Some(0)
                || target.miner
                || target.stats.naval
                || target.stats.air
                || target.stats.aircraft
                || target.stats.primary.base <= 0
                || target.stats.building
            {
                continue;
            }
            let pos = target.center();
            // Distant guns and pumps need a unit that can cross. A second
            // local producer may still answer on its own side of the water.
            let mut local = false;
            let mut works = false;
            let mut barracks = false;
            for b in &t.w.bases {
                if b.pos.d(pos) > REACH * REACH {
                    continue;
                }
                if b.pos.d(t.w.home) <= REACH * REACH || t.map.land_reachable(b.pos) {
                    local = true;
                    break;
                }
                match t.book.kind(b.code) {
                    Kind::Factory => works = true,
                    Kind::Barracks => barracks = true,
                    _ => {}
                }
            }
            if !local && !works && !barracks {
                continue;
            }
            shore.landed = true;
            let near = local && pos.d(t.w.home) <= 22 * 22;
            match target.object.category {
                "vehicle" if t.policy.knobs.on("tank-ashore") => {
                    shore.armour += 1;
                    shore.near_vehicle |= near;
                    defended_by_foot += usize::from(local || barracks);
                }
                "infantry" => shore.near_infantry |= near,
                _ => {}
            }
        }
        shore.overrun = hunters(defended_by_foot, t.w.count(&[HUNTER])) > 0
            && count_kind(t.w, t.book, Kind::Barracks) > 0
            && offered(t, HUNTER);
        if crate::airsea::shore_guard(t)
            && t.w.surplus.is_some_and(|n| n >= 0)
            && let Some((at, boats)) = crate::airsea::incoming_landing(t)
        {
            let (covered, cover) = ShoreCover::assess(t, boats, None);
            shore.cover = cover;
            if !covered && !shore.near_infantry && !shore.near_vehicle {
                shore.watch = watch(t, at);
            }
        }
        shore
    }
}

fn local(t: &Turn, b: &Object) -> bool {
    b.hp != Some(0)
        && b.raw["underConstruction"] != true
        && b.raw["online"] != false
        && b.pos.d(t.w.home) <= REACH * REACH
        && t.map.land_reachable(b.pos)
}

/// Local infantry credited against the current reinforcement need.
/// No authority to take a land assignment or interrupt a boarding.
#[derive(Clone, Copy, Default)]
pub(crate) struct ShoreCover {
    boats: usize,
    guards: [Option<Actor>; 2],
}

impl ShoreCover {
    pub(crate) fn holds(&self, id: Actor) -> bool {
        self.guards.contains(&Some(id))
    }

    pub(crate) fn in_fog(self, t: &Turn) -> Self {
        if self.guards.iter().any(Option::is_some) {
            Self::assess(t, self.boats, Some(self)).1
        } else {
            Self::default()
        }
    }

    fn assess(t: &Turn, boats: usize, prior: Option<Self>) -> (bool, Self) {
        use crate::{knowledge, outpost::fortify::ground_gun};
        let w = t.w;
        let ready = |u: &Object| {
            local(t, u)
                && !w.loaded(*u)
                && u.raw["moving"] != true
                && u.raw["mission"] != "Enter"
                && t.book.profile(*u).guns(false).next().is_some()
        };
        // Existing guns and dedicated specialists cover the first approaches.
        let posts = w
            .bases
            .iter()
            .filter(|b| local(t, b) && ground_gun(t, b.code));
        let specialists = w.units.iter().filter(|u| {
            (crate::airsea::landing::COMMANDOS.contains(&u.code) || u.code == "VIRUS") && ready(u)
        });
        let mut n = posts.chain(specialists).take(boats).count();
        let mut cover = Self {
            boats,
            ..Default::default()
        };
        let guards = w
            .units
            .iter()
            .filter(|u| knowledge::BASIC_INFANTRY_CODES.contains(&u.code) && ready(u))
            .filter_map(|&u| t.ids.current(u).filter(|_| !t.book.profile(u).engineer))
            .filter(|&id| prior.is_none_or(|p| p.holds(id) && !t.ids.slot_only(id)));
        for (slot, id) in cover.guards.iter_mut().take(boats - n).zip(guards) {
            *slot = Some(id);
            n += 1;
        }
        (n == boats, cover)
    }
}

/// One uncovered approach can sponsor one inexpensive local guard. Two
/// visible hulls can justify a second post, never two assumed manifests.
/// Fog or a withdrawal releases the bid without cancelling paid work.
fn watch(t: &Turn, at: Cell) -> Option<Watch> {
    use crate::{ballistics, knowledge, outpost::fortify::ground_gun};
    let w = t.w;
    let queue = list(w.view, "production");
    for q in queue {
        let code = text(q, "type");
        let guard = knowledge::barracks_emplacements()
            .map(|(_, gun)| gun)
            .chain(knowledge::BASIC_INFANTRY_CODES.iter().copied())
            .find(|&c| c == code);
        if let Some(code) = guard {
            return Some(Watch { code, queued: true });
        }
    }
    // Passage to the core is a deadline for a useful reinforcement.
    // A boat can put troops ashore sooner. Do not borrow a future offer,
    // clear a busy lane or pull anybody off their present assignment.
    let speed = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy && e.center() == at && crate::airsea::TRANSPORT.contains(&e.object.code)
        })
        .map(|e| e.stats.speed)
        .max()?;
    let due = ballistics::closing(point(at).distance(point(w.home)), 0, 0, speed)?;
    let ready = |code: &str, lane: &str| {
        let s = t.book.get(code, lane, 0, None);
        s.cost_known
            && s.price > 0
            && w.cash.is_some_and(|cash| cash >= s.price)
            && !queue.iter().any(|q| q["category"] == lane)
            && w.offers
                .iter()
                .any(|a| a["kind"] == "produce" && a["category"] == lane && a["type"] == code)
    };
    if w.bases
        .iter()
        .any(|b| local(t, b) && t.book.kind(b.code) == Kind::ConYard)
    {
        for (_, code) in knowledge::barracks_emplacements() {
            if !ready(code, "defense") || !ground_gun(t, code) {
                continue;
            }
            let s = t.book.get(code, "building", 0, None);
            if w.surplus?.saturating_add(s.power) >= 0
                && t.book
                    .duration(s, 1)
                    .is_some_and(|n| n.saturating_add(t.book.builds) <= due)
            {
                return Some(Watch {
                    code,
                    queued: false,
                });
            }
        }
    }
    for (camp, _) in knowledge::barracks_emplacements() {
        let Some(code) = knowledge::factory_product("infantry", camp) else {
            continue;
        };
        if !ready(code, "infantry") {
            continue;
        }
        let s = t.book.get(code, "infantry", 0, None);
        let range = crate::valuation::range_cells(s, false) * buro_search::SCALE;
        if range > 0
            && t.book.duration(s, 1).is_some_and(|n| {
                served(t, camp, |b| {
                    local(t, b)
                        && t.book.kind(b.code) == Kind::Barracks
                        && ballistics::closing(
                            point(b.pos).distance(point(w.home)),
                            0,
                            range,
                            s.speed,
                        )
                        .is_some_and(|travel| n.saturating_add(travel) <= due)
                })
            })
        {
            return Some(Watch {
                code,
                queued: false,
            });
        }
    }
    None
}
