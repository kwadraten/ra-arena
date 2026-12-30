//! Optional short building chains. Hypothetical future anchors never grant
//! placement permission. Only an offered placement receives a bias.
use crate::{combat::Turn, economy::*, investment::Investment, production::Production, world::*};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
pub mod clearance;
mod delivery;
pub(crate) use delivery::{Delivery, Departures};
mod geometry;
mod route;
#[cfg(test)]
mod tests;
mod value;
use geometry::{Layout, Rect};
#[derive(Clone, Copy)]
struct Build {
    code: &'static str,
    size: (i32, i32),
    adj: i32,
    link: bool,
    power: i32,
    price: i32,
    time: i32,
    credit: i32,
}

#[derive(Default)]
pub(crate) struct Extension {
    pub request: Option<(u8, &'static str)>,
    pub prefer_chain: bool,
    exclusion: Option<(Cell, i32)>,
    defer: Option<&'static str>,
    goal: Option<Cell>,
    path: Vec<(&'static str, Cell)>,
    reserved_site: Option<(&'static str, Cell)>,
    picks: BTreeMap<String, (Cell, i32)>,
    reason: &'static str,
    estimate: i64,
    spend: i32,
    credit: i32,
    frames: i32,
    mobile: Option<(i32, i32)>,
    relocation: Option<(i32, i32)>,
    trials: usize,
    blocked: usize,
    stock: i64,
    fresh: bool,
    gain: i64,
    anchors: usize,
    protected: bool,
    proximity: Option<(i32, i32, i32, usize)>,
    // Only cells a miner can actually be assigned to in this view.
    harvest: BTreeSet<Cell>,
    obstacles: Vec<Cell>,
}

impl Extension {
    /// Would a sale strand the next foundation or an outstanding clearance?
    /// Only a second live building can take over the provider's role.
    pub(crate) fn needs_anchor(&self, t: &Turn, b: Object) -> bool {
        let Some(provider) = Rect::anchor(b, t.book.profile(b)) else {
            return false;
        };
        self.path
            .first()
            .copied()
            .into_iter()
            .chain(self.reserved_site)
            .any(|(code, at)| {
                let s = t.book.get(code, "building", 0, None);
                let site = Rect {
                    at,
                    size: s.footprint,
                };
                geometry::shape(site.size)
                    && provider.ring(site, s.adjacent)
                    && !t.w.bases.iter().any(|&other| {
                        other.pos != b.pos
                            && Rect::anchor(other, t.book.profile(other))
                                .is_some_and(|r| r.ring(site, s.adjacent))
                    })
            })
    }

    pub fn diagnostic(&self) -> Value {
        json!({"request":self.request,"preferChain":self.prefer_chain,"reason":self.reason,
        "goal":self.goal.map(|p|[p.0,p.1]),"path":self.path.iter().map(|(k,p)|(k,p.0,p.1)).collect::<Vec<_>>(),
        "picks":self.picks.iter().map(|(k,(p,v))|(k,p.0,p.1,v)).collect::<Vec<_>>(),
        "gain":self.estimate,"bridgeCost":self.spend,"reuse":self.credit,"frames":self.frames,
        "mobile":self.mobile,"relocation":self.relocation,"trials":self.trials,"blocked":self.blocked,
        "stock":self.stock,"fresh":self.fresh,"net":self.gain,"anchors":self.anchors,
        "guarded":self.protected,"nearest":self.proximity,
        "blockedOre":self.obstacles.iter().map(|p|[p.0,p.1]).collect::<Vec<_>>()})
    }
    pub fn accepts(&self, t: &Turn, action: &Value) -> bool {
        let Some(at) = Cell::at(action) else {
            return false;
        };
        let code = text(action, "type");
        if self.defer == Some(code) {
            return false;
        }
        self.exclusion.is_none_or(|(p, radius)| {
            let size = t.book.get(code, "building", 0, None).footprint;
            geometry::shape(size) && Rect { at, size }.dist(p) > radius * radius
        })
    }
    pub fn bias(&self, code: &str, at: Cell) -> i32 {
        self.picks
            .get(code)
            .filter(|(p, _)| *p == at)
            .map_or(0, |(_, v)| -*v)
    }
}
const DEFENSE: &[&str] = crate::knowledge::EXTENSION_DEFENSE_CODES;
fn better_mobile(mobile: Option<(i32, i32)>, cost: i32, frames: i32) -> bool {
    mobile.is_some_and(|(c, f)| c <= cost || f <= frames)
}

impl Extension {
    fn beaten(&self, cost: i32, frames: i32) -> bool {
        better_mobile(self.mobile, cost, frames) || better_mobile(self.relocation, cost, frames)
    }

    fn survey(&mut self, t: &Turn, market: &Investment, p: &Production, goal: Cell) {
        let w = t.w;
        self.goal = Some(goal);
        self.reason = "covered";
        if w.bases
            .iter()
            .any(|b| REFINERY.contains(&b.code) && b.pos.d(goal) < 100)
        {
            return;
        }
        self.reason = "unsafe";
        if t.intel.knowledge.avoid(w.home, goal)
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.danger > 0 && e.center().d(goal) <= 144)
        {
            return;
        }
        let l = Layout::read(t, goal);
        self.anchors = l.anchors.len();
        let Some(&origin) = l.anchors.first() else {
            self.reason = "no-anchor";
            return;
        };
        self.mobile = value::mobile(t, goal);
        self.relocation = market.relocation_quote(goal);
        (self.stock, self.fresh) = value::reserve(t, market, goal);
        self.protected = w.bases.iter().any(|&b| {
            let s = t.book.profile(b);
            let radius = s.primary.range / 256;
            s.primary.ground
                && s.primary.base > 0
                && radius > 0
                && b.pos.d(goal) <= (radius + 3).pow(2)
        });
        self.estimate = market.extension_gain;
        self.reason = "stock";
        if self.estimate <= 0 || self.stock < 1600 {
            return;
        }
        let mut types = Vec::new();
        let mut available = BTreeSet::new();
        let mut placing = BTreeSet::new();
        for o in &w.offers {
            match text(o, "kind") {
                "produce" => {
                    available.insert(text(o, "type"));
                }
                "place" => {
                    placing.insert(text(o, "type"));
                }
                _ => {}
            }
        }
        let lane = list(w.view, "production")
            .iter()
            .find(|q| q["category"] == "building");
        let paid = placing
            .iter()
            .copied()
            .find(|c| !DEFENSE.contains(c))
            .or_else(|| lane.map(|q| text(q, "type")));
        let ready = paid.is_some_and(|code| placing.contains(code))
            || lane.is_some_and(|q| q["state"] == "ready");
        for &code in POWER
            .iter()
            .chain(BARRACKS)
            .chain(FACTORY)
            .chain(REFINERY)
            .chain(DEFENSE)
        {
            // A queued building can hide both its own produce menu and
            // that of the next dock. The latter is a geometric goal only.
            let dock = paid.is_some()
                && crate::knowledge::yard_links_by_refinery(code)
                    .is_some_and(|links| w.count(&[links.yard]) > 0);
            if !available.contains(code) && !placing.contains(code) && paid != Some(code) && !dock {
                continue;
            }
            if let Some(mut b) = value::build(t, p, code) {
                if paid == Some(code) {
                    // The production forecast already includes its payments.
                    b.credit = b.price;
                    b.time = if ready {
                        0
                    } else {
                        p.ready_in(t, code, "building")
                            .and_then(|n| i32::try_from(n).ok())
                            .unwrap_or(b.time)
                    };
                } else if t.intel.directive.development.order == Some(code)
                    || market.request.is_some_and(|(_, item)| item == code)
                {
                    // Reuse a scheduled product, but still charge it to cash.
                    b.credit = b.price;
                }
                types.push(b);
            }
        }
        self.reason = "placement";
        // Re-evaluate every actual position. Previously projected cells do not
        // imply current legal commands, even on unchanged terrain.
        let mut locations = BTreeMap::<&str, (i32, Cell)>::new();
        let mut points = Vec::new();
        for o in w.offers.iter().filter(|o| o["kind"] == "place").take(1024) {
            let Some(&b) = types.iter().find(|b| o["type"] == b.code) else {
                continue;
            };
            let Some(at) = Cell::at(o) else {
                continue;
            };
            let r = Rect { at, size: b.size };
            let distance = r.location(b.code, goal);
            let endpoint = DEFENSE.contains(&b.code);
            let refine = REFINERY.contains(&b.code);
            if endpoint && (self.protected || distance > 100 || !self.fresh)
                || refine && distance > 81
                || !endpoint && !refine && (!b.link || distance + 8 >= origin.dist(goal))
                || !l.place(t, b, at)
            {
                continue;
            }
            let score = (
                if endpoint {
                    distance + l.hazards.first().map_or(0, |p| r.dist(*p).min(200) / 3)
                } else {
                    distance
                },
                at,
            );
            if paid == Some(b.code) && (refine || b.link && !endpoint) {
                points.push(r);
            }
            locations
                .entry(b.code)
                .and_modify(|v| *v = (*v).min(score))
                .or_insert(score);
        }
        for (code, (d, at)) in locations {
            let bonus = if REFINERY.contains(&code) {
                900
            } else if DEFENSE.contains(&code) {
                420
            } else {
                650
            };
            self.picks.insert(code.to_owned(), (at, bonus - d.min(250)));
        }
        if !ready && lane.is_some_and(|q| !matches!(text(q, "state"), "building" | "ready")) {
            self.reason = "paused";
            return;
        }
        self.plan(
            t,
            market,
            p,
            &l,
            &types,
            route::Orders {
                available,
                paid,
                ready,
                points,
            },
        );
    }
}

pub(crate) fn assess(t: &Turn, market: &Investment, production: &Production) -> Extension {
    let mut x = Extension::default();
    if t.policy.knobs.on("extension")
        && t.policy.knobs.on("economy")
        && !market.selling
        && market.destination.is_none()
        && market.bridgehead().is_none()
        && let Some(goal) = market.next_field.or(market.stretch)
    {
        x.survey(t, market, production, goal);
    }
    x
}
