//! Compare complete chains to a dock. Re-score the first link over the real
//! placement menu as soon as it is ready. No future tile grants an order.
use super::*;

pub(super) struct Orders<'a> {
    pub available: BTreeSet<&'a str>,
    pub paid: Option<&'a str>,
    pub ready: bool,
    pub points: Vec<Rect>,
}

#[derive(Clone)]
struct Prefix {
    end: Rect,
    links: Vec<(Build, Rect)>,
    spend: i32,
    reuse: i32,
    uncommitted: i32,
    frames: i32,
    power: i32,
}

impl Prefix {
    fn extend(&self, b: Build, rect: Rect, paid: bool) -> Self {
        let mut path = self.clone();
        path.end = rect;
        path.links.push((b, rect));
        path.spend += b.price;
        path.reuse += b.credit;
        if !paid {
            path.uncommitted += b.price;
        }
        path.frames += b.time;
        path.power += b.power;
        path
    }

    fn rank(&self, goal: Cell) -> (i32, Cell) {
        let burden = self.spend - self.reuse + self.frames / 4;
        (self.end.dist(goal).isqrt() * 256 + burden, self.end.at)
    }
}

struct Delivery {
    prefix: Prefix,
    dest: Rect,
    obstacles: Vec<Cell>,
    net: i64,
    score: i64,
}

impl Prefix {
    fn deliver(
        &self,
        extension: &Extension,
        layout: &Layout,
        dock: Build,
        goal: Cell,
        dest: Rect,
    ) -> Option<Delivery> {
        let distance = dest.location(dock.code, goal);
        let extra = self.spend - self.reuse;
        let net = extension
            .estimate
            .min(extension.stock / 2 - i64::from(dock.price))
            - i64::from(extra + self.frames / 3);
        if distance > 64
            || !self.links.is_empty() && (net <= 700 || extension.beaten(extra, self.frames))
        {
            return None;
        }
        let obstacles: Vec<_> = dest.cells().filter(|p| layout.ore.contains(p)).collect();
        // A clean equivalent site wins over mining. Geometry uses the
        // same price to shortlist the final foundation candidates.
        let score = net - i64::from(geometry::haul(distance, obstacles.len()));
        Some(Delivery {
            prefix: self.clone(),
            dest,
            obstacles,
            net,
            score,
        })
    }
}

impl Orders<'_> {
    fn order(
        &self,
        bid: &Delivery,
        dock: Build,
        prod: &Production,
        market: &Investment,
        gain: i64,
    ) -> Option<(u8, &'static str)> {
        let next = usize::from(self.paid.is_some());
        let b = bid.prefix.links.get(next).map_or(dock, |v| v.0);
        let is_dock = b.code == dock.code;
        if !self.available.contains(b.code)
            || self.paid == Some(b.code)
            || prod.requested(b.code)
            || !prod.can_request("building")
            || is_dock && (gain < 800 || market.request.is_some_and(|(_, c)| MINER.contains(&c)))
        {
            return None;
        }
        let priority = if is_dock {
            219
        } else if b.credit == 0 {
            207
        } else if bid.net >= 2400 {
            220
        } else {
            215
        };
        Some((priority, b.code))
    }
}

impl Extension {
    fn choose(
        &mut self,
        b: Delivery,
        dock: Build,
        orders: &Orders,
        market: &Investment,
        production: &Production,
    ) {
        self.request = orders.order(&b, dock, production, market, self.estimate);
        self.spend = b.prefix.spend;
        self.credit = b.prefix.reuse;
        self.gain = b.net;
        self.frames = b.prefix.frames + dock.time;
        self.obstacles = b.obstacles;
        self.path = b
            .prefix
            .links
            .iter()
            .map(|(build, r)| (build.code, r.at))
            .collect();
        self.path.push((dock.code, b.dest.at));
        self.reason = if b.prefix.links.is_empty() {
            "direct"
        } else {
            "link"
        };
        // No real move is vetoed by an unavailable product, a predicted
        // clearance, or a negative return.
        self.prefer_chain = b.net > 0
            && self.obstacles.is_empty()
            && (self.request.is_some() || orders.paid == Some(dock.code))
            && (orders.available.contains(dock.code) || orders.paid == Some(dock.code))
            && (!orders.ready || orders.paid != Some(dock.code) || orders.points.contains(&b.dest))
            && (self.mobile.is_some() || self.relocation.is_some())
            && !self.beaten(self.spend - self.credit, b.prefix.frames);
        if orders.ready && self.path.len() > 1 {
            let (code, at) = self.path[0];
            // Preserve the ordinary score for traffic and blocked exits.
            self.picks.insert(code.to_owned(), (at, 800));
        }
    }

    pub(super) fn plan(
        &mut self,
        t: &Turn,
        market: &Investment,
        production: &Production,
        layout: &Layout,
        types: &[Build],
        orders: Orders,
    ) {
        let Some(goal) = self.goal else { return };
        let Some(&dock) = types
            .iter()
            .filter(|b| REFINERY.contains(&b.code) && b.code != "YAREFN")
            .min_by_key(|b| {
                (
                    orders.paid != Some(b.code),
                    !orders.available.contains(b.code),
                    b.price,
                    b.time,
                )
            })
        else {
            self.reason = "no-refinery";
            return;
        };
        let surplus = t.w.surplus.unwrap_or(-1);
        self.reason = "budget";
        if !self.fresh || surplus < 0 || self.stock < i64::from(dock.price) * 2 {
            return;
        }
        let budget = production.forecast(t, 1800);
        let cash = t.w.cash.unwrap_or_default();
        let pool = budget.free.min(cash.saturating_add(budget.income / 2));
        let cost = if orders.paid == Some(dock.code) {
            0
        } else {
            dock.price
        };
        if (cost > 0 || !orders.ready) && !value::affordable(cash, pool, 0, cost) {
            return;
        }
        let allowed = |b: &Build| {
            b.link
                && !REFINERY.contains(&b.code)
                && (!DEFENSE.contains(&b.code)
                    || !self.protected && layout.hazards.first().is_some_and(|v| v.d(goal) <= 400))
                && (b.credit > 0
                    || !BARRACKS.contains(&b.code)
                        && !FACTORY.contains(&b.code)
                        && b.price <= 900
                        && surplus < 180)
                && (orders.paid == Some(b.code) || orders.available.contains(b.code))
        };
        let links: Vec<_> = types.iter().copied().filter(allowed).take(6).collect();
        // If a building is on the belt it must be the first link. A
        // proposed alternative cannot erase the committed product.
        let fixed = orders.paid.filter(|&c| c != dock.code);
        let mut frontier: Vec<_> = layout
            .anchors
            .iter()
            .take(3)
            .map(|&end| Prefix {
                end,
                links: Vec::new(),
                spend: 0,
                reuse: 0,
                uncommitted: 0,
                frames: 0,
                power: surplus,
            })
            .collect();
        let mut best: Option<Delivery> = None;
        self.harvest = clearance::targets(t, market, goal);
        self.reason = "no-path";
        for depth in 0..=3 {
            let mut next = Vec::new();
            for prefix in &frontier {
                let root = depth == 0;
                if (!root || fixed.is_none()) && prefix.power + dock.power >= 0 {
                    let sites = layout.project(t, dock, prefix.end, &prefix.links, goal, self);
                    for dest in sites {
                        if let Some(bid) = prefix.deliver(self, layout, dock, goal, dest)
                            && best.as_ref().is_none_or(|b| b.score < bid.score)
                        {
                            best = Some(bid);
                        }
                    }
                }
                if depth == 3
                    || self.trials >= 2048
                    || orders.paid == Some(dock.code)
                    || root && best.is_some()
                {
                    continue;
                }
                for &b in &links {
                    if root && fixed.is_some_and(|c| b.code != c)
                        || prefix.power + b.power < 0
                        || prefix.links.iter().any(|(prev, _)| prev.code == b.code)
                    {
                        continue;
                    }
                    let paid = root && fixed.is_some();
                    if paid && orders.ready && prefix.end != layout.anchors[0] {
                        // Every current offer was checked against all anchors.
                        continue;
                    }
                    let steps = if paid && orders.ready {
                        orders.points.clone()
                    } else {
                        layout.project(t, b, prefix.end, &prefix.links, goal, self)
                    };
                    for r in steps {
                        let path = prefix.extend(b, r, paid);
                        if value::affordable(cash, pool, path.uncommitted, cost)
                            && (paid || path.rank(goal).0 < prefix.rank(goal).0)
                        {
                            next.push(path);
                        }
                    }
                }
            }
            if next.is_empty() || depth == 0 && best.is_some() {
                break;
            }
            next.sort_by_key(|p| p.rank(goal));
            next.dedup_by_key(|p| (p.end.at, p.links.last().map(|b| b.0.code)));
            next.truncate(4);
            frontier = next;
        }
        if let Some(bid) = best {
            self.choose(bid, dock, &orders, market, production);
        }
    }
}
