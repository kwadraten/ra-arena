//! Cost of the first truck's route, shared with protection of active
//! haul lanes. This ranks offered sites only. Expansion, financing and
//! authorisation to place a building stay with their respective owners.
use super::*;
use crate::knowledge::unloading_pad;
use crate::rules::Stats;
use route::{Route, Tracks, Trip};

mod route;
mod stock;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
struct Dock {
    at: Cell,
    size: (i32, i32),
    pad: Cell,
    exit: Cell,
}

impl Dock {
    fn new(t: &Turn, code: &str, at: Cell) -> Option<Self> {
        let size = t.book.get(code, "building", 0, None).footprint;
        let pad = unloading_pad(t.book, code, at);
        let exit = Cell(pad.0 + 1, pad.1);
        // Only use this orientation with a confirmed east-edge pad.
        // Missing art and slave mines keep their separate fallback.
        (exit.0 == at.0 + size.0 && (at.1..at.1 + size.1).contains(&pad.1)).then_some(Self {
            at,
            size,
            pad,
            exit,
        })
    }

    fn covers(self, p: Cell) -> bool {
        (self.at.0..self.at.0 + self.size.0).contains(&p.0)
            && (self.at.1..self.at.1 + self.size.1).contains(&p.1)
    }
}

#[derive(Default)]
pub(super) struct Freight {
    pub(super) lanes: BTreeMap<Cell, Vec<Cell>>,
    prices: BTreeMap<String, BTreeMap<Cell, i32>>,
}

/// Visible interception is a soft cost. Use the actual miner and compare
/// the time to gather a load with how soon a weapon could reach the ore.
/// No assumed movement across a known ground separation.
fn exposure(t: &Turn, truck: &Stats, trip: &Trip) -> i32 {
    if !truck.body_known || truck.speed <= 0 {
        return 0;
    }
    let arrive = trip.road as i32 * 256 / (10 * truck.speed);
    let leave = arrive + truck.storage.clamp(1, 100) * t.book.gather.clamp(1, 901);
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0) && t.w.enemy(e.object.id))
        .filter_map(|e| {
            let attacker = &e.stats;
            let hit = attacker.hit(truck);
            if hit.damage <= 0 && !attacker.can_parasite(truck) && !attacker.can_control(truck) {
                return None;
            }
            let gap = point(e.center()).distance(point(trip.ore));
            let approach = (gap - hit.range).max(0);
            if gap < hit.min
                || approach > 20 * 256
                || approach > 0
                    && (attacker.speed <= 0
                        || !attacker.air
                            && !attacker.amphibious
                            && !t.intel.directive.operation.connected(e.center(), trip.ore))
            {
                return None;
            }
            let eta = approach / attacker.speed.max(1);
            (eta <= leave).then_some(if eta <= arrive { 450 } else { 225 })
        })
        .max()
        .unwrap_or(0)
}

/// At the first dock the FreeUnit can change the first trip. A discount
/// can suppress that unit (VERA production_refinery.rs). In an uncertain
/// market keep the ordinary pad estimate. Never book a worker or income.
fn first_dock(t: &Turn, market: &Investment, code: &str, truck: &Stats) -> bool {
    let depot = t.book.get(code, "building", 0, None);
    depot.footprint == (4, 3)
        && depot.cost_known
        && truck.cost_known
        && truck.price > 0
        && depot.price > truck.price
        && truck.speed > 0
        && truck.storage > 0
        && market.active == 0
        && t.w.count_codes(t.book.codes_of_role(Role::Miner)) == 0
        && t.w
            .bases
            .iter()
            .all(|&b| t.book.kind(b.code) != Kind::Refinery && t.book.profile(b).units_cost == 1000)
}

fn driven_legs(t: &Turn, worker: &str) -> i32 {
    if t.book.teleporter(worker) { 1 } else { 2 }
}

impl Freight {
    pub(super) fn cost(&self, code: &str, at: Cell) -> Option<i32> {
        self.prices.get(code)?.get(&at).copied()
    }

    pub(super) fn draw(
        t: &Turn,
        market: &Investment,
        taken: &BTreeSet<Cell>,
        listed: &[Cell],
    ) -> Self {
        let mut result = Self::default();
        let mut jobs = BTreeMap::<&str, BTreeSet<(bool, Cell)>>::new();
        let known = t.w.bases.iter().map(|b| (b.code, false, b.pos));
        let offered =
            t.w.offers
                .iter()
                .filter(|a| a["kind"] == "place")
                .filter_map(|a| Some((text(a, "type"), true, Cell::at(a)?)));
        for (code, new, at) in known.chain(offered) {
            if t.book.kind(code) == Kind::Refinery && !t.book.mine_host(code) {
                jobs.entry(code).or_default().insert((new, at));
            }
        }
        // All sites near a yard use one field. Allow separate landings but
        // bound work even in a large captured empire or an oversized menu.
        let count = jobs.values().map(BTreeSet::len).sum::<usize>().max(1);
        let limit = (16_384 / count).min(128);
        let mut fields = 3;
        for (code, jobs) in jobs {
            let Some(worker) = t
                .book
                .free_unit(code)
                .filter(|unit| t.book.deposits_at(unit, code))
            else {
                continue;
            };
            let truck = t.book.get(worker, "vehicle", 0, None);
            let opening = first_dock(t, market, code, &truck);
            let mut sites = jobs
                .into_iter()
                .filter_map(|(new, p)| Some((new, Dock::new(t, code, p)?)))
                .collect::<Vec<_>>();
            while let Some(&(_, dock)) = sites
                .iter()
                .min_by_key(|(new, d)| (!*new, d.exit.d(t.w.home), d.at))
            {
                if fields == 0 || limit == 0 {
                    return result;
                }
                fields -= 1;
                let core = dock.exit;
                let seeds = stock::sources(t, market, core, truck.storage, listed);
                let mut grid = Tracks::draw(t, core, taken, seeds);
                if opening {
                    grid.inspect_launch(t);
                }
                // Existing docks come first, so a candidate sees the
                // traffic it would add to a working lane.
                sites.retain(|&(new, d)| {
                    if d.exit.d(core) > 20 * 20 {
                        return true;
                    }
                    let mut budget = limit;
                    let price = match grid.route(d, &mut budget) {
                        Route::Arrived(trip) if new => {
                            let traffic = result.traffic(t, &grid, d, code, worker, &trip);
                            // Compare the first two deliveries (OBJECTS.md).
                            // Only the first driven leg can start off the pad.
                            let extra = if opening {
                                grid.launch(d, &trip, &mut budget).unwrap_or(0)
                                    / (2 * driven_legs(t, worker) as u32)
                            } else {
                                0
                            };
                            (trip.road + trip.charge + extra) as i32 * 9
                                + traffic
                                + exposure(t, &truck, &trip)
                        }
                        Route::Arrived(trip) => {
                            result.lanes.insert(d.at, trip.lane);
                            return false;
                        }
                        Route::Shut if new => 75 * 90,
                        Route::Shut => {
                            result.lanes.insert(d.at, vec![]);
                            return false;
                        }
                        Route::Unknown => return false,
                    };
                    result
                        .prices
                        .entry(code.to_owned())
                        .or_default()
                        .insert(d.at, price);
                    false
                });
            }
        }
        result
    }

    fn traffic(
        &self,
        t: &Turn,
        grid: &Tracks,
        d: Dock,
        code: &str,
        worker: &str,
        trip: &Trip,
    ) -> i32 {
        let neighbours =
            t.w.units
                .iter()
                .filter(|u| u.pos.d(d.exit) <= 12 * 12 && t.book.deposits_at(u.code, code))
                .take(3)
                .count() as i32;
        let shared = trip
            .lane
            .iter()
            .filter(|p| self.lanes.values().any(|lane| lane.contains(p)))
            .count() as i32;
        let served = t.w.bases.iter().any(|b| {
            t.book.deposits_at(worker, b.code)
                && unloading_pad(t.book, b.code, b.pos).d(trip.ore) <= 100
        });
        // A warp return doesn't meet outbound traffic on the road.
        let legs = driven_legs(t, worker);
        (2 - grid.shoulders(d)) * (45 + neighbours * 30 * legs)
            + shared.min(4) * 45 * legs
            + i32::from(served) * 540
    }
}
