//! Project the products unlocked by a simulated completion. A quote about
//! future access never authorizes production, placement, spending or travel.
use super::*;
use std::collections::BTreeSet;
use technology::Recipe;

#[cfg(test)]
pub(super) mod tests;

#[derive(Default)]
struct Stock {
    // Includes units in production, buildings awaiting placement and
    // facilities still under construction. None can supply a prerequisite.
    committed: usize,
    installed: usize,
    queued: bool,
}

/// Read once per observation, then reuse for every simulated branch.
pub(crate) struct Unlocks<'a> {
    book: &'a Book,
    house: &'a str,
    superweapons: bool,
    stock: BTreeMap<&'a str, Stock>,
    offered: BTreeSet<&'a str>,
    airport_docks: usize,
    occupied_docks: usize,
}

impl Book {
    fn airport_docks(&self, code: &str) -> usize {
        self.entries
            .get(code)
            .filter(|e| e.access.helipad)
            .map_or(0, |e| e.levels[0].docks as usize)
    }

    fn uses_dock(&self, code: &str) -> bool {
        if self.pad_aircraft.is_empty() {
            return self
                .entries
                .get(code)
                .is_some_and(|e| e.access.airports.is_some());
        }
        self.pad_aircraft
            .iter()
            .any(|k| k.eq_ignore_ascii_case(code))
    }

    pub(crate) fn unlocks<'a>(&'a self, w: &World<'a>, superweapons: bool) -> Unlocks<'a> {
        let mut stock = BTreeMap::<&str, Stock>::new();
        let mut airport_docks = 0;
        let mut occupied_docks = 0;
        for b in &w.bases {
            let item = stock.entry(b.code).or_default();
            item.committed += 1;
            if b.raw["underConstruction"] == false {
                // Open pads remain in the house count during a power loss.
                // Starting a new order separately needs a usable producer.
                airport_docks += self.airport_docks(b.code);
                if b.raw["online"] == true {
                    item.installed += 1;
                }
            }
        }
        for u in &w.units {
            let item = stock.entry(u.code).or_default();
            item.committed += 1;
            if u.raw["underConstruction"] != true {
                item.installed += 1;
            }
            if self.uses_dock(u.code) || u.category == "aircraft" && !self.known(u.code) {
                occupied_docks += 1;
            }
        }
        for row in list(w.view, "production") {
            let code = text(row, "type");
            let n = production_count(row);
            let item = stock.entry(code).or_default();
            item.committed += n;
            item.queued = true;
            if self.uses_dock(code) || row["category"] == "aircraft" && !self.known(code) {
                occupied_docks += n;
            }
        }
        Unlocks {
            book: self,
            house: list(w.view, "players")
                .iter()
                .find(|p| p["own"] == true)
                .map_or("", |p| text(p, "country")),
            superweapons,
            stock,
            offered: w
                .offers
                .iter()
                .copied()
                .filter(|v| v["kind"] == "produce")
                .map(|v| text(v, "type"))
                .collect(),
            airport_docks,
            occupied_docks,
        }
    }
}

impl Unlocks<'_> {
    pub(crate) fn queued(&self, code: &str) -> bool {
        self.stock.get(code).is_some_and(|s| s.queued)
    }
}

impl Book {
    // RequiredHouses and ForbiddenHouses apply to the current player.
    // The stock factory scan intersects the two type-level Owner masks,
    // even when the producer was captured and the original yard is gone.
    pub(super) fn supplies(&self, r: &Recipe, factory: &str) -> bool {
        let Some(plant) = self.entries.get(factory) else {
            return false;
        };
        let lane = plant.levels[0].factory;
        if lane.is_empty()
            || !r
                .lanes
                .map_or(lane == r.lane, |v| v.iter().any(|l| l == lane))
        {
            return false;
        }
        let owners = &r.entry.owners;
        owners.is_empty() || owners.iter().any(|c| plant.owners.contains(c))
    }
}

impl Unlocks<'_> {
    /// `completed` contains only additions that the caller has already
    /// cleared and advanced to completion, including repeated copies.
    /// Prices, delivery times and command admission remain with the caller.
    pub(crate) fn possible(&self, product: &str, completed: &[&str]) -> bool {
        let Some(r) = self.book.recipe(product, self.house, self.superweapons) else {
            return false;
        };
        // An explicit nonpositive limit depends on lifetime production,
        // which the current inventory alone cannot establish.
        if r.unknown || r.limit <= 0 || completed.iter().any(|c| !self.book.known(c)) {
            return false;
        }
        let count = self.stock.get(product).map_or(0, |s| s.committed)
            + completed.iter().filter(|&&c| c == product).count();
        if count >= r.limit as usize {
            return false;
        }
        let providers = self
            .stock
            .iter()
            .filter(|(_, n)| n.installed > 0)
            .map(|(&k, n)| (k, n.installed))
            .chain(completed.iter().map(|&k| (k, 1)));
        let has = |term: &String| {
            providers
                .clone()
                .any(|(k, _)| self.book.groups.meets(term, k))
        };
        if !r.needs.iter().all(has) && !r.entry.access.alternatives.iter().any(has) {
            return false;
        }
        let mut makers = providers.filter(|&(k, _)| self.book.supplies(&r, k));
        let Some(airports) = &r.entry.access.airports else {
            return makers.next().is_some();
        };

        // The order needs a compatible producer and a free house-wide pad.
        // Existing PadAircraft reserve their slots even when flying.
        if !makers.any(|(k, _)| airports.iter().any(|a| a.eq_ignore_ascii_case(k))) {
            return false;
        }
        let capacity = self.airport_docks
            + completed
                .iter()
                .map(|k| self.book.airport_docks(k))
                .sum::<usize>();
        let busy =
            self.occupied_docks + completed.iter().filter(|k| self.book.uses_dock(k)).count();
        capacity > busy
    }

    /// Only give marginal credit to the final completion. If a real order
    /// already exists in this observation, the project did not unlock it.
    pub(crate) fn opens(&self, product: &str, completed: &[&str]) -> bool {
        completed.split_last().is_some_and(|(_, before)| {
            !self.offered.contains(product)
                && self.possible(product, completed)
                && !self.possible(product, before)
        })
    }
}
