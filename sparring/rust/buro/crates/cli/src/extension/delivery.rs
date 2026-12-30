//! Current-turn placement dependencies during dispatch.
use super::*;
use crate::{execute::Intent, strategic::output};
#[cfg(test)]
mod tests;

/// Current own sites with evidence of a pending exit. An offered site
/// beside one of them may still work while the structure is on the map.
#[derive(Default)]
pub(crate) struct Departures {
    sites: BTreeSet<Cell>,
    anchors: BTreeMap<Cell, Rect>,
    width: i32,
}

impl Departures {
    pub(crate) fn read(t: &Turn, sites: BTreeSet<Cell>) -> Self {
        let mut view = Self {
            sites,
            ..Self::default()
        };
        if !view.sites.is_empty() && t.w.offers.iter().any(|v| v["kind"] == "place") {
            for &b in &t.w.bases {
                if (b.raw["underConstruction"] != true || view.contains(b.pos))
                    && let Some(rect) = Rect::anchor(b, t.book.profile(b))
                {
                    view.width = view.width.max(rect.size.0);
                    view.anchors.insert(b.pos, rect);
                }
            }
        }
        view
    }

    pub(crate) fn contains(&self, at: Cell) -> bool {
        self.sites.contains(&at)
    }

    /// Prefer an independent offer. Absence of a known local provider
    /// leaves allied support and unusual placement rules undecided.
    pub(crate) fn exposed(&self, t: &Turn, code: &str, at: Cell) -> bool {
        if self.anchors.is_empty() || !t.book.known(code) {
            return false;
        }
        let s = t.book.get(code, "building", 0, None);
        if !geometry::shape(s.footprint) || s.adjacent < 0 {
            return false;
        }
        let area = Rect {
            at,
            size: s.footprint,
        };
        // Only inspect columns that could intersect this building's ring.
        let lo = Cell(at.0 - s.adjacent - self.width, 0);
        let hi = Cell(area.end().0 + s.adjacent + 2, 0);
        let mut exposed = false;
        for (&p, &anchor) in self.anchors.range(lo..hi) {
            if anchor.ring(area, s.adjacent) {
                if !self.contains(p) {
                    return false;
                }
                exposed = true;
            }
        }
        exposed
    }
}

/// Each placed building needs one construction lane and one nearby
/// provider. The same house can serve both. An empty set is unknown:
/// the referee may have allowed an exceptional or allied site.
#[derive(Default)]
struct Site {
    area: Option<Rect>,
    yards: Vec<Cell>,
    anchors: Vec<Cell>,
}

impl Site {
    fn read(t: &Turn, at: Cell, s: crate::rules::Stats, prior: &BTreeSet<Cell>) -> Option<Self> {
        let mut site = Self {
            area: geometry::shape(s.footprint).then_some(Rect {
                at,
                size: s.footprint,
            }),
            ..Default::default()
        };
        let mut lost_yard = false;
        for &b in &t.w.bases {
            if b.hp == Some(0) {
                continue;
            }
            let profile = t.book.profile(b);
            if prior.contains(&b.pos) {
                lost_yard |= profile.factory == "building";
                continue;
            }
            if b.raw["underConstruction"] == true {
                continue;
            }
            if profile.factory == "building" && (prior.is_empty() || b.raw["online"] != false) {
                site.yards.push(b.pos);
            }
            if let Some(area) = site.area
                && let Some(provider) = Rect::anchor(b, profile)
                && provider.ring(area, s.adjacent)
            {
                site.anchors.push(b.pos);
            }
        }
        // A factory in Selling cannot deliver. A second working factory
        // anywhere on the map can still serve the same production lane.
        (!lost_yard || !site.yards.is_empty()).then_some(site)
    }

    fn stranded(&self, leaving: &BTreeSet<Cell>, next: Option<Cell>) -> bool {
        [&self.yards, &self.anchors].iter().any(|set| {
            !set.is_empty()
                && set
                    .iter()
                    .all(|&at| Some(at) == next || leaving.contains(&at))
        })
    }
}

/// Local to one pass of the existing command selection. Pending benefits
/// (new generation, load shed, or new anchors) need a later observation.
#[derive(Default)]
pub(crate) struct Delivery {
    sites: Vec<Site>,
    prior: BTreeSet<Cell>,
    leaving: BTreeSet<Cell>,
    debit: i32,
    pub(crate) conflicts: BTreeSet<&'static str>,
}

impl Delivery {
    pub(crate) fn begin(previous: &Departures) -> Self {
        Self {
            prior: previous.sites.clone(),
            ..Self::default()
        }
    }

    fn decline(&mut self, reason: &'static str) -> bool {
        self.conflicts.insert(reason);
        false
    }

    fn charge(&mut self, t: &Turn, cost: i32) -> bool {
        let total = self.debit.saturating_add(cost);
        // A lone command or an existing blackout belongs to its planner.
        // Do not let another debit darken a choice affordable on its own.
        if self.debit > 0
            && cost > 0
            && t.w
                .surplus
                .is_some_and(|s| s >= self.debit.min(cost) && s < total)
        {
            return self.decline("placement_power_conflict");
        }
        self.debit = total;
        true
    }

    pub(crate) fn admit(&mut self, t: &Turn, intent: Intent) -> bool {
        let Intent::Offered(a) = intent else {
            return true;
        };
        match text(a, "kind") {
            "sell" | "undeploy" => {
                let Some(&b) = t.w.bases.iter().find(|b| b.id == text(a, "unit")) else {
                    return true;
                };
                if self
                    .sites
                    .iter()
                    .any(|site| site.stranded(&self.leaving, Some(b.pos)))
                {
                    return self.decline("placement_anchor_conflict");
                }
                if b.hp.is_some()
                    && b.raw["underConstruction"] != true
                    && !self.prior.contains(&b.pos)
                    && !self.charge(t, output(t.book.profile(b), b).max(0))
                {
                    return false;
                }
                self.leaving.insert(b.pos);
            }
            "place" if matches!(text(a, "category"), "building" | "defense") => {
                let code = text(a, "type");
                if list(t.w.view, "production").iter().any(|q| {
                    q["category"] == a["category"]
                        && q["state"] == "ready"
                        && !text(q, "type").is_empty()
                        && q["type"] != code
                }) {
                    return self.decline("placement_queue_conflict");
                }
                let Some(at) = Cell::at(a) else { return true };
                if !t.book.known(code) {
                    return true;
                }
                let s = t.book.get(code, "building", 0, None);
                let Some(site) = Site::read(t, at, s, &self.prior) else {
                    return self.decline("placement_factory_departure");
                };
                if site.stranded(&self.leaving, None) {
                    return self.decline("placement_anchor_conflict");
                }
                if let Some(area) = site.area
                    && self
                        .sites
                        .iter()
                        .any(|other| other.area.is_some_and(|r| r.gap(area) == 0))
                {
                    return self.decline("placement_footprint_conflict");
                }
                if !self.charge(t, s.power.saturating_neg().max(0)) {
                    return false;
                }
                self.sites.push(site);
            }
            _ => {}
        }
        true
    }
}
