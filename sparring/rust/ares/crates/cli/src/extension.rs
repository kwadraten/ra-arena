//! Optional short building chains. Hypothetical future anchors never grant
//! placement permission. Only an offered placement receives a bias.
use crate::{combat::Turn, economy::*, investment::Investment, production::Production, world::*};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
pub mod clearance;
mod geometry;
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
    picks: BTreeMap<String, (Cell, i32)>,
    reason: &'static str,
    estimate: i64,
    spend: i32,
    credit: i32,
    frames: i32,
    mobile: Option<(i32, i32)>,
    trials: usize,
    blocked: usize,
    stock: i64,
    fresh: bool,
    gain: i64,
    anchors: usize,
    protected: bool,
    proximity: Option<(i32, i32, i32, usize)>,
}

impl Extension {
    pub fn diagnostic(&self) -> Value {
        json!({"request":self.request,"preferChain":self.prefer_chain,"reason":self.reason,
        "goal":self.goal.map(|p|[p.0,p.1]),"path":self.path.iter().map(|(k,p)|(k,p.0,p.1)).collect::<Vec<_>>(),
        "picks":self.picks.iter().map(|(k,(p,v))|(k,p.0,p.1,v)).collect::<Vec<_>>(),
        "gain":self.estimate,"bridgeCost":self.spend,"reuse":self.credit,"frames":self.frames,
        "mobile":self.mobile,"trials":self.trials,"blocked":self.blocked,
        "stock":self.stock,"fresh":self.fresh,"net":self.gain,"anchors":self.anchors,
        "guarded":self.protected,"nearest":self.proximity})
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
const DEFENSE: &[&str] = &["GAPILL", "NALASR", "YAGGUN", "TESLA", "ATESLA", "GTGCAN"];
fn better_mobile(mobile: Option<(i32, i32)>, cost: i32, frames: i32) -> bool {
    mobile.is_some_and(|(c, f)| c <= cost || f <= frames)
}

impl Extension {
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
        for &code in POWER
            .iter()
            .chain(BARRACKS)
            .chain(FACTORY)
            .chain(REFINERY)
            .chain(DEFENSE)
        {
            if !available.contains(code) && !placing.contains(code) {
                continue;
            }
            if let Some(b) = value::build(t, p, code) {
                types.push(b);
            }
        }
        self.reason = "placement";
        // Re-evaluate every actual position. Previously projected cells do not
        // imply current legal commands, even on unchanged terrain.
        let mut locations = BTreeMap::<&str, (i32, Cell)>::new();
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
        if placing.iter().any(|c| !DEFENSE.contains(c)) {
            return;
        }
        types.retain(|b| available.contains(b.code));
        self.reason = "wait";
        if !p.can_request("building") || t.w.count(FACTORY) == 0 || market.active < 2 {
            return;
        }
        let Some(&refine) = types
            .iter()
            .filter(|b| REFINERY.contains(&b.code) && b.code != "YAREFN")
            .min_by_key(|b| (b.price, b.time))
        else {
            self.reason = "no-refinery";
            return;
        };
        let budget = p.forecast(t, 1800);
        self.reason = "budget";
        if !self.fresh
            || budget.shortfall > 0
            || budget.stalled > 0
            || w.surplus.unwrap_or(-1) < 0
            || self.stock < i64::from(refine.price) * 2
        {
            return;
        }
        let cash = w.cash.unwrap_or_default();
        let pool = budget.free.min(cash.saturating_add(budget.income / 2));
        let links = types
            .iter()
            .filter(|b| {
                b.link
                    && !REFINERY.contains(&b.code)
                    && (!DEFENSE.contains(&b.code)
                        || !self.protected && l.hazards.first().is_some_and(|v| v.d(goal) <= 400))
                    && ((!BARRACKS.contains(&b.code) && !FACTORY.contains(&b.code)) || b.credit > 0)
                    && (b.credit > 0 || b.price <= 900 && w.surplus.unwrap_or_default() < 180)
            })
            .copied()
            .take(6)
            .collect::<Vec<_>>();
        self.reason = "no-path";
        for &base in l.anchors.iter().take(3) {
            let mut path = Vec::new();
            let mut from = base;
            let (mut spend, mut credit, mut frames, mut power) =
                (0, 0, 0, w.surplus.unwrap_or_default());
            for depth in 0..=3 {
                if let Some(dest) = l.project(t, refine, from, &path, goal, self)
                    && dest.location(refine.code, goal) <= 64
                {
                    // Do not pay for extra links when any anchor already supports a refinery.
                    if depth == 0 {
                        self.path = vec![(refine.code, dest.at)];
                        self.frames = refine.time;
                        self.spend = 0;
                        self.credit = 0;
                        self.request = None;
                        self.gain = 0;
                        self.prefer_chain = false;
                        self.reason = "direct";
                        if power + refine.power >= 0
                            && value::affordable(cash, pool, 0, refine.price)
                            && self.estimate >= 800
                            && market.request.is_none_or(|(_, c)| !MINER.contains(&c))
                        {
                            self.request = Some((219, refine.code));
                            self.prefer_chain = self.mobile.is_some_and(|(cost, _)| cost > 0);
                            self.gain = self.estimate.min(self.stock / 2 - i64::from(refine.price));
                        }
                        return;
                    }
                    if power + refine.power >= 0
                        && value::affordable(cash, pool, spend, refine.price)
                        && !better_mobile(self.mobile, spend - credit, frames)
                    {
                        let net = self.estimate.min(self.stock / 2 - i64::from(refine.price))
                            - i64::from(spend - credit + frames / 3);
                        if net > self.gain.max(700) {
                            self.path = path.iter().map(|(b, r)| (b.code, r.at)).collect();
                            self.path.push((refine.code, dest.at));
                            self.gain = net;
                            self.spend = spend;
                            self.credit = credit;
                            self.frames = frames + refine.time;
                            self.request = Some((
                                if path[0].0.credit > 0 && net >= 2400 {
                                    220
                                } else if path[0].0.credit > 0 {
                                    215
                                } else {
                                    207
                                },
                                path[0].0.code,
                            ));
                            self.reason = "link";
                            self.prefer_chain = self.mobile.is_some();
                        }
                    }
                    break;
                }
                if depth >= 3 || self.trials >= 2048 {
                    break;
                }
                let mut best = None;
                for &b in &links {
                    if power + b.power < 0 || path.iter().any(|(old, _)| old.code == b.code) {
                        continue;
                    }
                    if let Some(r) = l.project(t, b, from, &path, goal, self) {
                        let merit = (from.dist(goal).isqrt() - r.dist(goal).isqrt()) * 256
                            - b.price
                            + b.credit
                            - b.time / 4;
                        if merit > 0 && best.is_none_or(|(score, _, _)| merit > score) {
                            best = Some((merit, b, r));
                        }
                    }
                }
                let Some((_, b, r)) = best else {
                    break;
                };
                power += b.power;
                spend += b.price;
                credit += b.credit;
                frames += b.time;
                path.push((b, r));
                from = r;
            }
        }
    }
}

pub(crate) fn assess(t: &Turn, market: &Investment, production: &Production) -> Extension {
    let mut x = Extension::default();
    if t.policy.knobs.on("extension")
        && t.policy.knobs.on("economy")
        && !market.imminent
        && !market.selling
        && market.destination.is_none()
        && market.bridgehead().is_none()
        && let Some(goal) = market.next_field.or(market.stretch)
    {
        x.survey(t, market, production, goal);
    }
    x
}
