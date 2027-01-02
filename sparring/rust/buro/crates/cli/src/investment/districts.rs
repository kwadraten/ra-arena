//! Depot location and empty-truck transfers. Never interrupt loaded trucks.
use super::*;
use crate::navigation::Navigation;
#[derive(Default)]
pub(super) struct Relocations {
    moving: BTreeMap<Actor, (Cell, Cell, u32)>,
    next: u32,
}

fn value(t: &Turn, f: Field) -> i64 {
    let (o, g) = volume(&t.map.atlas, f);
    o * i64::from(t.book.ore) + g * i64::from(t.book.gems)
}

impl Investment {
    /// Use the newly allocated territory, not the total value of the map.
    /// A field in overlapping build radii pays only once. Tiny deposits
    /// below the clustering threshold cannot fund a new district on their own.
    pub(super) fn mining_stock(&self, t: &Turn) -> Option<i64> {
        let map = t.map;
        if !t.policy.knobs.on("expansion") || t.policy.maritime() || t.book.ore <= 0 {
            return None;
        }
        if map.atlas.fields.is_empty() {
            return (map.atlas.revision != 0 || map.recent_coverage(t.w.home, t.w.frame) >= 12)
                .then_some(0);
        }
        let op = &t.intel.directive.operation;
        let mut stock = 0;
        for &f in &self.reserve.live {
            if self.safety.unsafe_field(f.pos) || op.ownership(f.pos).is_some_and(|(ours, _)| !ours)
            {
                continue;
            }
            if t.w.bases.iter().any(|b| {
                b.pos.d(f.pos) <= 18 * 18
                    && b.hp != Some(0)
                    && matches!(t.book.kind(b.code), Kind::ConYard | Kind::Refinery)
                    && op.connected(b.pos, f.pos)
            }) {
                stock += value(t, f);
            }
        }
        Some(stock)
    }

    pub(super) fn districts(&mut self, t: &Turn, fields: &[Field]) {
        let w = t.w;
        if !t.policy.knobs.on("expansion") || !t.map.has_terrain() {
            return;
        }
        let target = t
            .intel
            .knowledge
            .primary()
            .and_then(|e| e.capital)
            .or(t.map.atlas.opposite);
        let mut best = None;
        let mut project = None;
        for &b in w
            .bases
            .iter()
            .filter(|b| t.book.kind(b.code) == Kind::ConYard)
            .take(8)
        {
            let Some(links) = crate::knowledge::yard_links(b.code) else {
                continue;
            };
            let mut capital = 0;
            for &f in fields.iter().filter(|f| b.pos.d(f.pos) <= 22 * 22) {
                let stock = value(t, f);
                if stock < 2000
                    || self.safety.unsafe_field(f.pos)
                    || danger(t, f.pos) > 0
                    || !t.intel.directive.operation.connected(b.pos, f.pos)
                {
                    continue;
                }
                capital += stock;
                let docks = w
                    .bases
                    .iter()
                    .filter(|o| {
                        o.code == links.refinery
                            && crate::knowledge::unloading_pad(t.book, o.code, o.pos).d(f.pos) < 324
                    })
                    .count();
                if docks > 0
                    || links.faction == crate::knowledge::Faction::Yuri && self.mines.enabled
                    || b.pos.d(f.pos) > 18 * 18
                {
                    continue;
                }
                let stats = t.book.get(links.refinery, "building", 0, None);
                let bid = patch(
                    t,
                    links.worker,
                    f.pos,
                    f,
                    t.book.builds + t.book.duration(stats, 1).unwrap_or(1200),
                );
                let net = bid.income(1, 5400) - i64::from(stats.price);
                let score = net + stock / 20 - i64::from(b.pos.d(f.pos)) * 2;
                if score > 0 && project.is_none_or(|(v, _)| score > v) {
                    project = Some((score, f.pos));
                }
            }
            let remote = w
                .bases
                .iter()
                .any(|p| t.book.kind(p.code) == Kind::Factory && p.pos.d(b.pos) > 24 * 24);
            let closer = target.is_none_or(|goal| {
                w.bases.iter().any(|p| {
                    t.book.kind(p.code) == Kind::Factory
                        && cells(p.pos, goal) > cells(b.pos, goal) + 6
                })
            });
            if remote && closer && capital > 0 {
                let score =
                    capital.min(80000) - target.map_or(0, |p| i64::from(cells(b.pos, p)) * 150);
                if best.is_none_or(|(v, _)| score > v) {
                    best = Some((score, b.pos));
                }
            }
        }
        self.hub = best.map(|(_, p)| p);
        self.depot_goal = project.map(|(_, p)| p);
    }

    pub(super) fn rebalance_mines<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        nav: &mut Navigation,
    ) {
        let w = t.w;
        if !t.policy.knobs.on("expansion")
            || self.recovery.lock.is_some()
            || self.dispatch.len() < 2
            || !w.view["exploredTerrain"].is_array()
        {
            self.rebalance.moving.clear();
            return;
        }
        let now = w.frame;
        let mut counts = vec![0usize; self.dispatch.len()];
        let mut sources = Vec::new();
        self.rebalance.moving.retain(|id, (p, _, end)| {
            *end > now
                && t.ids
                    .get(*id)
                    .is_some_and(|u| num(u.raw, "cargo") == Some(0))
                && self.dispatch.iter().any(|(q, n)| p == q && *n > 0)
        });
        for (&id, &u) in &t.ids.units {
            if !t.book.has_role(u.code, Role::Miner) || t.book.mine_crew(u.code).is_some() {
                continue;
            }
            if let Some(&(p, goal, _)) = self.rebalance.moving.get(&id) {
                if a.occupied.contains(&id)
                    || danger(t, p) > 0
                    || self.safety.unsafe_field(p)
                    || t.intel.knowledge.avoid(u.pos, goal)
                {
                    self.rebalance.moving.remove(&id);
                } else if u.pos.d(goal) > 16 {
                    if let Some(i) = self.dispatch.iter().position(|x| x.0 == p) {
                        counts[i] += 1;
                    }
                    a.occupied.insert(id);
                    self.traffic.drive(t, u, goal, 161, a, out);
                    continue;
                } else {
                    self.rebalance.moving.remove(&id);
                    a.events.push("miner_arrived");
                    if let Some(best) = w
                        .actions(u)
                        .filter(|x| x["kind"] == "harvest")
                        .filter_map(|x| {
                            let q = Cell::at(x)?;
                            (q.d(p) <= 144 && danger(t, q) == 0).then_some((q, x))
                        })
                        .min_by_key(|(q, _)| (w.ore_at(*q) != Some(true), q.d(u.pos)))
                    {
                        out.push((165, Intent::Offered(best.1)));
                        a.occupied.insert(id);
                    }
                }
            }
            if let Some((i, _)) = self
                .dispatch
                .iter()
                .enumerate()
                .min_by_key(|(_, x)| u.pos.d(x.0))
            {
                counts[i] += 1;
                if !a.occupied.contains(&id) && num(u.raw, "cargo") == Some(0) && u.can("march") {
                    sources.push((id, u, i));
                }
            }
        }
        if now < self.rebalance.next || self.imminent || sources.is_empty() {
            return;
        }
        let mut best = None;
        for (to, &(p, need)) in self.dispatch.iter().enumerate() {
            if counts[to] >= need || self.safety.unsafe_field(p) || danger(t, p) > 0 {
                continue;
            }
            let Some(&field) = self.reserve.live.iter().find(|f| f.pos == p) else {
                continue;
            };
            for &(id, u, from) in &sources {
                let (old, want) = self.dispatch[from];
                if counts[from] <= want
                    || from == to
                    || old.d(p) < 18 * 18
                    || (counts[from] == 1 && self.active >= 3 && w.cash.unwrap_or(0) < 1200)
                    || !t.intel.directive.operation.connected(u.pos, p)
                    || t.intel.knowledge.avoid(u.pos, p)
                {
                    continue;
                }
                let depot = crate::knowledge::yard_links_by_worker(u.code)
                    .filter(|links| links.faction == crate::knowledge::Faction::Alliance)
                    .map_or(
                        crate::knowledge::yard_links_for(crate::knowledge::Faction::Soviet)
                            .refinery,
                        |links| links.refinery,
                    );
                let gate = |q: Cell| {
                    w.bases
                        .iter()
                        .filter(|b| b.code == depot)
                        .map(|&b| dock(b))
                        .filter(|c| c.d(q) < 324)
                        .min_by_key(|c| c.d(q))
                };
                let Some(g) = gate(p) else {
                    continue;
                };
                let Some(goal) = w
                    .ores
                    .iter()
                    .filter(|(q, _)| q.d(p) <= 144 && t.map.walk(*q))
                    .min_by_key(|(q, gem)| (!*gem, g.d(*q)))
                    .map(|x| x.0)
                else {
                    continue;
                };
                if danger(t, goal) > 0 || t.intel.knowledge.avoid(u.pos, goal) {
                    continue;
                }
                let speed = t.book.profile(u).speed;
                let horizon = 7200;
                let dst = patch(t, u.code, g, field, 0);
                let lost = self
                    .reserve
                    .live
                    .iter()
                    .find(|f| f.pos == old)
                    .zip(gate(old))
                    .map_or(0, |(f, b)| {
                        let src = patch(t, u.code, b, *f, 0);
                        let n = self.ports[from];
                        src.service(counts[from], horizon, n)
                            - src.service(counts[from] - 1, horizon, n)
                    });
                let n = self.ports[to];
                let gain =
                    dst.service(counts[to] + 1, horizon, n) - dst.service(counts[to], horizon, n);
                let net = gain * i64::from((horizon - travel(u.pos, goal, speed)).max(0))
                    / i64::from(horizon)
                    - lost;
                if net > 0 && best.is_none_or(|(v, _, _, _, _)| net > v) {
                    best = Some((net, id, u, p, goal));
                }
            }
        }
        if let Some((_, id, u, p, goal)) = best {
            self.rebalance.next = now + 96;
            if let Some((eta, _)) = nav.travel(t, u, goal, t.book.profile(u).speed)
                && eta < 3600
            {
                self.rebalance
                    .moving
                    .insert(id, (p, goal, now + eta as u32 * 2 + 480));
                a.occupied.insert(id);
                self.traffic.drive(t, u, goal, 161, a, out);
                a.events.push("miner_transfer");
            }
        }
    }
}
